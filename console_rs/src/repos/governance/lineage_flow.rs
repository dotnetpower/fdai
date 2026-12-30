// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Data lineage of the ontology screen: what was read, for which resource, which rule was broken,
//! what was decided, what followed, and how it ended.
//!
//! Every number is a full count. The rows behind it are kept small in memory for a minute, so a click
//! that narrows the picture counts again without asking the database.

use super::*;
use crate::repos::overview::subscription_scope_hash;

pub(crate) const FLOW_PATH: &str = "/api/v1/governance/ontology/lineage/flow";
/// Areas in the order of the screen.
const AREAS: [&str; 6] = ["compute", "network", "data", "access", "watch", "rest"];
const NO_TYPE: &str = "?";
const REST: &str = "*rest";
const STAGES: usize = 6;
/// The deepest level of each column: area, type, resource. Origin, rule. Action, action type.
const LAST_LEVEL: [usize; STAGES] = [0, 2, 1, 0, 1, 0];
/// A column opens by itself while it shows no more entries than this.
const EASY_TO_READ: usize = 7;

/// The area of a resource type as the pictures name it.
pub(super) fn area_name(kind: &str) -> &'static str {
    AREAS[area_of(kind)]
}

fn area_of(kind: &str) -> usize {
    let starts = |list: &[&str]| list.iter().any(|p| kind.starts_with(p));
    let has = |list: &[&str]| list.iter().any(|p| kind.contains(p));
    if starts(&["network.", "microsoft.network", "microsoft.cdn", "managed-certificate"]) {
        1
    } else if starts(&["authorization.", "managed-identity"]) {
        3
    } else if starts(&["observability.", "log-workspace", "application-insights", "action-group"]) {
        4
    } else if starts(&["disk", "object-storage", "secret-store", "backup-vault"])
        || has(&["sql", "cache", "cosmos"])
    {
        2
    } else if starts(&[
        "compute.", "llm-", "ai-", "app-service", "workflow.", "container-registry",
        "microsoft.containerregistry", "event-grid",
    ]) || has(&["kubernetes"])
    {
        0
    } else {
        5
    }
}

/// What followed a verdict, from the last approval record and the last state of the action.
fn action_step(run: &str, hil: &str) -> &'static str {
    let run = run.strip_prefix("agent.action_run.").unwrap_or(run);
    match (run, hil) {
        ("succeeded", _) => "done",
        ("rolled_back", _) => "undone",
        ("failed", _) => "failed",
        ("executing" | "queued" | "held" | "rolling_back", _) => "running",
        ("rejected", _) | (_, "hil.rejected" | "hil.denied") => "refused",
        ("expired", _) | (_, "hil.timeout" | "hil.expired") => "late",
        ("superseded", _) => "gone",
        ("", "") => "none",
        (_, "") => "plan",
        _ => "asked",
    }
}

/// How a violation ended, from the reason of the record that closed it.
fn ending(open: bool, reason: &str) -> &'static str {
    match (open, reason) {
        (true, _) => "open",
        (_, "the_resource_was_deleted") => "deleted",
        (_, "the_cloud_provider_no_longer_reports_it") => "unreported",
        (_, "") => "closed",
        (_, "reclassified_as_finding") => "moved",
        _ => "passed",
    }
}

fn severity_rank(severity: &str) -> u8 {
    match severity {
        "critical" => 0,
        "high" => 1,
        "medium" => 2,
        "low" => 3,
        _ => 4,
    }
}

/// Short names for texts that repeat in many rows.
#[derive(Default)]
struct Words {
    list: Vec<String>,
    at: HashMap<String, u32>,
}

impl Words {
    fn id(&mut self, word: &str) -> u32 {
        if let Some(found) = self.at.get(word) {
            return *found;
        }
        let id = u32::try_from(self.list.len()).unwrap_or(u32::MAX);
        self.list.push(word.to_string());
        self.at.insert(word.to_string(), id);
        id
    }

    fn get(&self, id: u32) -> &str {
        self.list.get(id as usize).map_or("", String::as_str)
    }
}

struct Place {
    id: String,
    name: String,
    kind: u32,
    area: usize,
    /// One bit for each source that read it.
    read_by: u64,
    reads: Vec<(u8, u32)>,
    /// False for a resource that only an old violation still names.
    current: bool,
}

struct Item {
    id: String,
    place: usize,
    rule: u32,
    origin: u32,
    verdict: u32,
    action: &'static str,
    action_type: u32,
    end: &'static str,
    severity: u32,
    at: String,
}

struct Source {
    id: String,
    reads: u64,
    last: String,
}

pub(crate) struct Snapshot {
    words: Words,
    places: Vec<Place>,
    items: Vec<Item>,
    sources: Vec<Source>,
    /// What the newest violation of a rule says.
    says: HashMap<u32, String>,
    titles: HashMap<String, (String, String)>,
    counted_share: f64,
    judged_without_record: i64,
    taken_at: u64,
}

/// Which part of the picture is asked for. An empty text means everything.
#[derive(Clone, Default)]
pub(crate) struct Ask {
    pub(crate) all: bool,
    pub(crate) subscription: String,
    pub(crate) source: String,
    pub(crate) area: String,
    pub(crate) resource_type: String,
    pub(crate) resource_id: String,
    pub(crate) origin: String,
    pub(crate) rule: String,
    pub(crate) verdict: String,
    pub(crate) action: String,
    pub(crate) action_type: String,
    pub(crate) result: String,
}

impl Ask {
    /// How deep each column is narrowed: 0 is not at all, 1 is the first level.
    fn depth(&self) -> [usize; STAGES] {
        let deepest = |list: &[&String]| list.iter().rposition(|v| !v.is_empty()).map_or(0, |i| i + 1);
        [
            deepest(&[&self.source]),
            deepest(&[&self.area, &self.resource_type, &self.resource_id]),
            deepest(&[&self.origin, &self.rule]),
            deepest(&[&self.verdict]),
            deepest(&[&self.action, &self.action_type]),
            deepest(&[&self.result]),
        ]
    }
}

struct Part<'a> {
    places: Vec<&'a Place>,
    items: Vec<&'a Item>,
}

impl Snapshot {
    fn item_parts<'a>(&'a self, item: &'a Item, stage: usize) -> Vec<&'a str> {
        match stage {
            1 => self.place_parts(&self.places[item.place]).to_vec(),
            2 => vec![self.words.get(item.origin), self.words.get(item.rule)],
            3 => vec![self.words.get(item.verdict)],
            4 if item.action != "none" && !self.words.get(item.action_type).is_empty() => {
                vec![item.action, self.words.get(item.action_type)]
            }
            4 => vec![item.action],
            _ => vec![item.end],
        }
    }

    fn place_parts<'a>(&'a self, place: &'a Place) -> [&'a str; 3] {
        [AREAS[place.area], self.words.get(place.kind), &place.id]
    }

    fn part(&self, ask: &Ask) -> Part<'_> {
        let fits = |want: &str, have: &str| want.is_empty() || want == have;
        let scope = match ask.subscription.as_str() {
            "" | "all" => String::new(),
            other => subscription_scope_hash(other),
        };
        let reader = self.sources.iter().position(|s| s.id == ask.source);
        let here = |p: &Place| {
            let [area, kind, id] = self.place_parts(p);
            (scope.is_empty() || id.split('/').next() == Some(scope.as_str()))
                && (ask.source.is_empty() || reader.is_some_and(|bit| p.read_by >> bit & 1 == 1))
                && fits(&ask.area, area)
                && fits(&ask.resource_type, kind)
                && fits(&ask.resource_id, id)
        };
        let inside: Vec<bool> = self.places.iter().map(here).collect();
        let items: Vec<&Item> = self
            .items
            .iter()
            .filter(|i| {
                inside[i.place]
                    && (ask.all || i.end == "open")
                    && fits(&ask.origin, self.words.get(i.origin))
                    && fits(&ask.rule, self.words.get(i.rule))
                    && fits(&ask.verdict, self.words.get(i.verdict))
                    && fits(&ask.action, i.action)
                    && fits(&ask.action_type, self.words.get(i.action_type))
                    && fits(&ask.result, i.end)
            })
            .collect();
        // A pick to the right of the resources leaves only the resources it passes through.
        let hit: Option<HashSet<usize>> = (ask.depth()[2..].iter().any(|d| *d > 0))
            .then(|| items.iter().map(|i| i.place).collect());
        let places = self
            .places
            .iter()
            .enumerate()
            .filter(|(at, p)| p.current && inside[*at] && hit.as_ref().is_none_or(|h| h.contains(at)))
            .map(|(_, p)| p)
            .collect();
        Part { places, items }
    }

    fn title(&self, rule: &str) -> Option<&(String, String)> {
        self.titles.get(&rule.to_ascii_lowercase())
    }

    /// Open violations by resource as [id, rule, severity], and what each of those rules is called.
    pub(crate) fn open_violations(&self) -> (HashMap<&str, Vec<[&str; 3]>>, Map<String, Value>) {
        let mut open: HashMap<&str, Vec<[&str; 3]>> = HashMap::new();
        let mut rules = Map::new();
        for i in self.items.iter().filter(|i| i.end == "open" && i.id.starts_with("finding:")) {
            let rule = self.words.get(i.rule);
            open.entry(&self.places[i.place].id).or_default().push([&i.id, rule, self.words.get(i.severity)]);
            if !rules.contains_key(rule) {
                let title = self.title(rule);
                rules.insert(
                    rule.to_string(),
                    json!({ "title_ko": title.map(|t| &t.0), "title_en": title.map(|t| &t.1), "say": self.says.get(&i.rule) }),
                );
            }
        }
        (open, rules)
    }

    /// The columns of the picture. `most` limits the entries of a column; the others become one.
    pub(crate) fn flow(&self, ask: &Ask, most: usize) -> Value {
        let part = self.part(ask);
        let depth = ask.depth();
        let narrowed = depth.iter().any(|d| *d > 0);
        let key = |parts: &[&str], level: usize| parts[..parts.len().min(level + 1)].join("|");

        // 1. The level of each column: one below the pick, and deeper while that stays readable.
        let mut level = [0_usize; STAGES];
        for stage in 1..STAGES {
            if !narrowed {
                break;
            }
            level[stage] = depth[stage].min(LAST_LEVEL[stage]);
            while level[stage] < LAST_LEVEL[stage] {
                let mut seen: HashSet<String> = HashSet::new();
                let next = level[stage] + 1;
                let readable = if stage == 1 {
                    part.places.iter().all(|p| {
                        seen.insert(key(&self.place_parts(p), next));
                        seen.len() <= EASY_TO_READ
                    })
                } else {
                    part.items.iter().all(|i| {
                        seen.insert(key(&self.item_parts(i, stage), next));
                        seen.len() <= EASY_TO_READ
                    })
                };
                if !readable {
                    break;
                }
                level[stage] = next;
            }
        }

        // 2. Count every entry.
        let mut columns: Vec<HashMap<String, (u64, u64)>> = vec![HashMap::new(); STAGES];
        if narrowed || !ask.subscription.is_empty() && ask.subscription != "all" {
            for (bit, count) in part.places.iter().flat_map(|p| &p.reads) {
                let id = &self.sources[usize::from(*bit)].id;
                if ask.source.is_empty() || ask.source == *id {
                    columns[0].entry(id.clone()).or_default().0 += u64::from(*count);
                }
            }
        } else {
            for source in &self.sources {
                columns[0].insert(source.id.clone(), (source.reads, 0));
            }
        }
        for place in &part.places {
            columns[1].entry(key(&self.place_parts(place), level[1])).or_default().0 += 1;
        }
        for item in &part.items {
            columns[1].entry(key(&self.item_parts(item, 1), level[1])).or_default().1 += 1;
            for stage in 2..STAGES {
                let entry = key(&self.item_parts(item, stage), level[stage]);
                columns[stage].entry(entry).or_default().0 += 1;
            }
        }

        // 3. Order them and join the small ones.
        let mut spots: Vec<HashMap<String, usize>> = Vec::with_capacity(STAGES);
        let mut shown: Vec<Value> = Vec::with_capacity(STAGES);
        for (stage, column) in columns.into_iter().enumerate() {
            let mut list: Vec<(String, (u64, u64))> = column.into_iter().collect();
            list.sort_by(|a, b| {
                let bad = if stage == 1 { b.1 .1.cmp(&a.1 .1) } else { std::cmp::Ordering::Equal };
                bad.then(b.1 .0.cmp(&a.1 .0)).then(a.0.cmp(&b.0))
            });
            let rest = if list.len() > most { list.split_off(most - 1) } else { Vec::new() };
            let mut spot: HashMap<String, usize> = HashMap::new();
            let mut nodes: Vec<Value> = Vec::new();
            for (at, (k, (n, v))) in list.into_iter().enumerate() {
                nodes.push(self.node(stage, &k, n, v));
                spot.insert(k, at);
            }
            if !rest.is_empty() {
                let (n, v) = rest.iter().fold((0, 0), |sum, x| (sum.0 + x.1 .0, sum.1 + x.1 .1));
                let at = nodes.len();
                nodes.push(json!({ "k": REST, "n": n, "v": v, "many": rest.len() }));
                spot.extend(rest.into_iter().map(|(k, _)| (k, at)));
            }
            spots.push(spot);
            shown.push(json!({ "level": level[stage], "nodes": nodes }));
        }

        // 4. What passes together, so that the screen can draw and light every line exactly.
        let mut paths: BTreeMap<(u64, [usize; STAGES - 1]), u64> = BTreeMap::new();
        for item in &part.items {
            let mut at = [0_usize; STAGES - 1];
            for stage in 1..STAGES {
                at[stage - 1] = spots[stage][&key(&self.item_parts(item, stage), level[stage])];
            }
            *paths.entry((self.places[item.place].read_by, at)).or_default() += 1;
        }
        let mut groups: BTreeMap<(u64, usize), u64> = BTreeMap::new();
        for place in &part.places {
            let at = spots[1][&key(&self.place_parts(place), level[1])];
            *groups.entry((place.read_by, at)).or_default() += 1;
        }

        let count = |test: &dyn Fn(&Item) -> bool| part.items.iter().filter(|i| test(i)).count();
        json!({
            "measurement_status": "measured",
            "source": "postgres-direct",
            "scope": if ask.all { "all" } else { "open" },
            "taken_at": self.taken_at,
            "sources": self.sources.iter()
                .map(|s| json!({ "id": s.id, "reads": s.reads, "last": s.last }))
                .collect::<Vec<_>>(),
            "reads_complete": self.counted_share >= 1.0,
            "reads_counted_share": self.counted_share,
            "judged_without_record": self.judged_without_record,
            "totals": {
                "resources": part.places.len(),
                "violations": part.items.len(),
                "judged": count(&|i| self.words.get(i.verdict) != "none"),
                "acted": count(&|i| i.action != "none"),
                "passed": count(&|i| i.end == "passed"),
            },
            "columns": shown,
            // [sources that read it as bits, entry of columns 1 to 5, violations]
            "paths": paths.into_iter()
                .map(|((bits, at), n)| json!([bits.to_string(), at, n]))
                .collect::<Vec<_>>(),
            // [sources that read it as bits, entry of column 1, resources]
            "groups": groups.into_iter()
                .map(|((bits, at), n)| json!([bits.to_string(), at, n]))
                .collect::<Vec<_>>(),
        })
    }

    fn node(&self, stage: usize, key: &str, n: u64, v: u64) -> Value {
        let mut node = json!({ "k": key, "n": n });
        if stage == 1 {
            node["v"] = json!(v);
            if let Some(id) = key.splitn(3, '|').nth(2) {
                node["name"] = json!(self.places.iter().find(|p| p.id == id).map(|p| &p.name));
            }
        }
        if let (2, Some((_, rule))) = (stage, key.split_once('|')) {
            if let Some((ko, en)) = self.title(rule) {
                node["title_ko"] = json!(ko);
                node["title_en"] = json!(en);
            }
            node["say"] = json!(self.words.at.get(rule).and_then(|id| self.says.get(id)));
        }
        node
    }

    /// The entries one level below `under` in one column, or all entries of a `level`, the largest
    /// first, and how many there are. `more` says that an entry can be opened further.
    pub(crate) fn entries(
        &self, ask: &Ask, stage: usize, level: usize, under: &str, search: &str, from: usize, limit: usize,
    ) -> (usize, Vec<Value>) {
        let part = self.part(ask);
        let mut tally: HashMap<String, (u64, u64, bool)> = HashMap::new();
        let inside = format!("{under}|");
        let mut put = |parts: &[&str], n: u64, v: u64| {
            if parts.len() <= level {
                return;
            }
            let key = parts[..=level].join("|");
            if under.is_empty() || key.starts_with(&inside) {
                let one = tally.entry(key).or_default();
                *one = (one.0 + n, one.1 + v, one.2 || parts.len() > level + 1);
            }
        };
        match stage {
            0 if ask.depth().iter().all(|d| *d == 0) && ask.subscription.is_empty() => {
                self.sources.iter().for_each(|s| put(&[&s.id], s.reads, 0));
            }
            0 => part.places.iter().flat_map(|p| &p.reads).for_each(|(bit, n)| {
                if let Some(s) = self.sources.get(usize::from(*bit)).filter(|s| ask.source.is_empty() || s.id == ask.source) {
                    put(&[&s.id], u64::from(*n), 0);
                }
            }),
            1 => {
                part.places.iter().for_each(|p| put(&self.place_parts(p), 1, 0));
                part.items.iter().for_each(|i| put(&self.item_parts(i, 1), 0, 1));
            }
            _ => part.items.iter().for_each(|i| put(&self.item_parts(i, stage), 1, 0)),
        }
        let find = search.trim().to_lowercase();
        let mut list: Vec<(String, (u64, u64, bool))> = tally
            .into_iter()
            .filter(|(key, _)| find.is_empty() || key.to_lowercase().contains(&find))
            .collect();
        list.sort_by(|a, b| (b.1.1, b.1.0).cmp(&(a.1.1, a.1.0)).then_with(|| a.0.cmp(&b.0)));
        let total = list.len();
        let page = list.into_iter().skip(from).take(limit).map(|(key, (n, v, more))| {
            let mut node = self.node(stage, &key, n, v);
            node["more"] = json!(more);
            node
        });
        (total, page.collect())
    }

    /// One violation or incident by its ID, solved or not.
    pub(crate) fn one(&self, id: &str) -> Option<Value> {
        self.items.iter().find(|i| i.id == id).map(|i| self.item(i))
    }

    /// One page of the violations, the most serious first, and how many there are.
    pub(crate) fn page(&self, ask: &Ask, search: &str, from: usize, limit: usize) -> (usize, Vec<Value>) {
        let find = search.trim().to_lowercase();
        let mut items = self.part(ask).items;
        if !find.is_empty() {
            let mut rules: HashMap<u32, bool> = HashMap::new();
            items.retain(|i| {
                let place = &self.places[i.place];
                *rules.entry(i.rule).or_insert_with(|| {
                    let rule = self.words.get(i.rule);
                    let title = self.title(rule).map_or(String::new(), |(ko, en)| format!("{ko} {en}"));
                    let say = self.says.get(&i.rule).map_or("", String::as_str);
                    format!("{rule} {title} {say}").to_lowercase().contains(&find)
                }) || place.name.to_lowercase().contains(&find)
                    || place.id.to_lowercase().contains(&find)
            });
        }
        let rank = |i: &Item| (severity_rank(self.words.get(i.severity)), i.action == "none");
        items.sort_by(|a, b| {
            rank(a).cmp(&rank(b)).then_with(|| b.at.cmp(&a.at)).then_with(|| a.id.cmp(&b.id))
        });
        let total = items.len();
        let page = items.into_iter().skip(from).take(limit).map(|i| self.item(i)).collect();
        (total, page)
    }

    fn item(&self, i: &Item) -> Value {
        let place = &self.places[i.place];
        let rule = self.words.get(i.rule);
        let title = self.title(rule);
        json!({
            "id": i.id,
            "resource_id": place.id,
            "resource_name": place.name,
            "resource_type": self.words.get(place.kind),
            "area": AREAS[place.area],
            "read_by": place.reads.iter().filter_map(|(bit, _)| self.sources.get(usize::from(*bit)).map(|s| &s.id)).collect::<Vec<_>>(),
            "resource_exists": place.current,
            "rule_id": rule,
            "title_ko": title.map(|t| &t.0),
            "title_en": title.map(|t| &t.1),
            "say": self.says.get(&i.rule),
            "origin": self.words.get(i.origin),
            "severity": self.words.get(i.severity),
            "verdict": self.words.get(i.verdict),
            "action": i.action,
            "action_type": self.words.get(i.action_type),
            "result": i.end,
            "detected_at": i.at,
        })
    }
}

// ---------------------------------------------------------------------------
// Counting the reads
// ---------------------------------------------------------------------------

/// Read records are never changed or deleted, so each one is counted once and the count is kept.
#[derive(Default)]
struct ReadCount {
    /// Every record up to this number is in the counts.
    through: i64,
    complete: bool,
    sources: Vec<Source>,
    /// By source and by the hash of the resource ID, because the IDs are long.
    each: HashMap<(u8, i64), u32>,
    /// Where the reads of a source are: how many are in each block of record numbers.
    blocks: HashMap<String, std::collections::BTreeMap<i64, i64>>,
}

/// How many record numbers one question covers.
const READ_STEP: i64 = 200_000;
/// How many record numbers one block holds.
const BLOCK: i64 = 5_000;
/// A request counts this long and leaves the rest to the next one.
const COUNT_BUDGET: std::time::Duration = std::time::Duration::from_millis(1_200);

fn count_reads_sql(after: i64, through: i64) -> String {
    format!(
        "SELECT source_identity, \
           CASE WHEN subject_kind = 'object' THEN hashtextextended(subject_ref, 0) END, count(*), \
           to_char(max(observed_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), watermark / {BLOCK} \
         FROM inventory_observation_journal WHERE watermark > {after} AND watermark <= {through} \
         GROUP BY GROUPING SETS ((1, 2), (1, 5))"
    )
}

impl ReadCount {
    fn add(&mut self, rows: &[Vec<Option<String>>]) {
        for row in rows {
            let (id, n) = (cell_str(row, 0), cell_i64(row, 2).unwrap_or(0).max(0));
            if let Some(block) = cell_i64(row, 4) {
                *self.blocks.entry(id).or_default().entry(block).or_default() += n;
                continue;
            }
            let last = cell_str(row, 3);
            let at = self.sources.iter().position(|s| s.id == id).unwrap_or_else(|| {
                self.sources.push(Source { id, reads: 0, last: String::new() });
                self.sources.len() - 1
            });
            let source = &mut self.sources[at];
            source.reads += n.unsigned_abs();
            if last > source.last {
                source.last = last;
            }
            if let (Some(hash), Ok(bit @ 0..=63)) = (cell_i64(row, 1), u8::try_from(at)) {
                let entry = self.each.entry((bit, hash)).or_default();
                *entry = entry.saturating_add(u32::try_from(n).unwrap_or(u32::MAX));
            }
        }
    }

    /// Counts what is new. The answer is the share that is counted, and the records of the last
    /// minutes, which are not kept because a slow writer may still add one between them.
    async fn catch_up(&mut self, db: &DbHandle) -> Result<(f64, ReadCount), String> {
        let ends = db
            .query_single_readonly(
                "SELECT (SELECT max(watermark) FROM inventory_observation_journal), \
                   (SELECT watermark FROM inventory_observation_journal \
                    WHERE recorded_at < now() - interval '10 minutes' ORDER BY watermark DESC LIMIT 1), \
                   (SELECT min(watermark) FROM inventory_observation_journal)",
            )
            .await?;
        let row = ends.rows.first().cloned().unwrap_or_default();
        let newest = cell_i64(&row, 0).unwrap_or(0);
        let settled = cell_i64(&row, 1).unwrap_or(0);
        let first = cell_i64(&row, 2).unwrap_or(1) - 1;
        if newest < self.through {
            *self = Self::default(); // another database took its place
        }
        self.through = self.through.max(first);
        let started = Instant::now();
        while self.through < settled {
            let to = (self.through + READ_STEP).min(settled);
            let rows = db.query_single_readonly(&count_reads_sql(self.through, to)).await?;
            self.add(&rows.rows);
            self.through = to;
            if started.elapsed() > COUNT_BUDGET {
                break;
            }
        }
        self.complete = self.through >= settled;
        if !self.complete {
            let share = (self.through - first) as f64 / (newest - first).max(1) as f64;
            return Ok((share.min(0.999), Self::default()));
        }
        let mut latest = Self {
            sources: self.sources.iter().map(|s| Source { id: s.id.clone(), reads: 0, last: String::new() }).collect(),
            ..Self::default()
        };
        if newest > self.through {
            let rows = db.query_single_readonly(&count_reads_sql(self.through, newest)).await?;
            latest.add(&rows.rows);
        }
        Ok((1.0, latest))
    }
}

/// The ranges of record numbers to look through for the newest `want` reads of a source below
/// `before`, or nothing while the reads are still being counted. A source that seldom reads would
/// need a walk through the whole journal without them.
pub(super) async fn where_source_reads(
    db: &DbHandle,
    source: &str,
    before: i64,
    want: i64,
) -> Option<Vec<(i64, i64)>> {
    let kept = READ_COUNTS.get()?.lock().await;
    let reads = kept.get(&db.cache_scope_key()).filter(|r| r.complete)?;
    let mut ranges = vec![(reads.through + 1, i64::MAX)];
    let mut found = 0;
    let blocks = reads.blocks.get(source);
    for (block, n) in blocks.into_iter().flat_map(|b| b.range(..=before / BLOCK).rev()) {
        // The block that `before` cuts may hold only newer reads, so it does not count.
        if found >= want {
            break;
        }
        if *block < before / BLOCK {
            found += n;
        }
        let from = block * BLOCK;
        match ranges.last_mut() {
            Some((first, _)) if *first == from + BLOCK => *first = from,
            _ => ranges.push((from, from + BLOCK - 1)),
        }
    }
    Some(ranges)
}

type ReadCounts = tokio::sync::Mutex<HashMap<u64, ReadCount>>;
static READ_COUNTS: OnceLock<ReadCounts> = OnceLock::new();

// ---------------------------------------------------------------------------
// Loading
// ---------------------------------------------------------------------------

const PLACES_SQL: &str = "SELECT id, COALESCE(NULLIF(properties->>'type', ''), properties->>'resource_type', ''), \
    COALESCE(NULLIF(properties->>'name', ''), regexp_replace(id, '^.*/', '')), hashtextextended(id, 0) \
    FROM ontology_resource WHERE object_type = 'Resource'";

/// Violations with the last record of each step. Judged ones whose violation is gone come as a count.
const FINDINGS_SQL: &str = "WITH told AS MATERIALIZED (SELECT correlation_id AS id, \
      (array_agg(COALESCE(entry->>'route', '') ORDER BY seq DESC) FILTER (WHERE action_kind = 'control_loop.t0_evaluate'))[1] AS route, \
      (array_agg(action_kind ORDER BY seq DESC) FILTER (WHERE action_kind LIKE 'agent.action\\_run.%'))[1] AS run, \
      (array_agg(entry->>'action_type' ORDER BY seq DESC) FILTER (WHERE action_kind LIKE 'agent.action\\_run.%'))[1] AS act, \
      (array_agg(action_kind ORDER BY seq DESC) FILTER (WHERE action_kind IN ('hil.requested','hil.approved','hil.denied','hil.rejected','hil.timeout','hil.expired')))[1] AS hil, \
      (array_agg(COALESCE(NULLIF(entry->>'reason', ''), 'checked') ORDER BY seq DESC) FILTER (WHERE action_kind = 'control_loop.compliant'))[1] AS ended \
    FROM audit_log WHERE correlation_id LIKE 'finding:%' GROUP BY 1) \
    SELECT 'finding:' || f.id, f.resource_ref, f.rule_id, COALESCE(NULLIF(f.details->>'source_provider', ''), 'fdai'), \
      f.severity, f.state = 'open', to_char(f.detected_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
      COALESCE(t.route, ''), COALESCE(t.run, ''), COALESCE(t.act, ''), COALESCE(t.hil, ''), COALESCE(t.ended, ''), \
      (SELECT count(*) FROM told WHERE route IS NOT NULL) \
    FROM ontology_finding f LEFT JOIN told t ON t.id = 'finding:' || f.id";

const INCIDENTS_SQL: &str = "WITH opened AS (SELECT DISTINCT ON (correlation_id) correlation_id AS id, entry, created_at \
      FROM audit_log WHERE action_kind = 'incident.open' AND correlation_id IS NOT NULL ORDER BY correlation_id, seq), \
    ended AS (SELECT DISTINCT ON (correlation_id) correlation_id AS id, entry FROM audit_log \
      WHERE action_kind = 'incident.transition' ORDER BY correlation_id, seq DESC) \
    SELECT o.id, COALESCE(NULLIF(o.entry->>'resource_id', ''), o.entry->>'resource_ref', ''), COALESCE(o.entry->>'rule_id', ''), \
      'incident', COALESCE(o.entry->>'severity', ''), COALESCE(e.entry->>'to_state', '') NOT IN ('resolved', 'closed'), \
      to_char(o.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), COALESCE(o.entry->>'gate_route', ''), \
      '', '', '', CASE WHEN e.entry->>'reason' = 'reclassified_as_finding' THEN 'reclassified_as_finding' ELSE '' END \
    FROM opened o LEFT JOIN ended e USING (id)";

/// What the newest violation of each rule says.
const SAYS_SQL: &str = "SELECT DISTINCT ON (rule_id) rule_id, left(details->>'observation', 400) \
    FROM ontology_finding WHERE COALESCE(details->>'observation', '') <> '' ORDER BY rule_id, detected_at DESC";

async fn load(db: &DbHandle) -> Result<Snapshot, String> {
    let count = async {
        let mut kept = READ_COUNTS.get_or_init(ReadCounts::default).lock().await;
        let reads = kept.entry(db.cache_scope_key()).or_default();
        let (share, latest) = reads.catch_up(db).await?;
        Ok::<_, String>((kept, share, latest))
    };
    let (places, findings, incidents, says, (kept, counted_share, latest)) = tokio::try_join!(
        db.query_single_readonly(PLACES_SQL),
        db.query_single_readonly(FINDINGS_SQL),
        db.query_single_readonly(INCIDENTS_SQL),
        db.query_single_readonly(SAYS_SQL),
        count,
    )?;
    let none = ReadCount::default();
    let reads = kept.get(&db.cache_scope_key()).unwrap_or(&none);
    // The latest records start with the kept sources, so a source has the same bit in both.
    let mut sources: Vec<Source> = Vec::new();
    for (at, one) in latest.sources.iter().enumerate().map(|(i, s)| (i, Some(s))).chain(
        (latest.sources.len()..reads.sources.len()).map(|i| (i, None)),
    ) {
        let old = reads.sources.get(at);
        let id = one.or(old).map(|s| s.id.clone()).unwrap_or_default();
        let last = one.map(|s| &s.last).into_iter().chain(old.map(|s| &s.last)).max().cloned();
        let total = one.map_or(0, |s| s.reads) + old.map_or(0, |s| s.reads);
        sources.push(Source { id, reads: total, last: last.unwrap_or_default() });
    }
    let bits = u8::try_from(sources.len().min(64)).unwrap_or(0);

    let mut words = Words::default();
    let mut list: Vec<Place> = Vec::with_capacity(places.rows.len());
    let mut at: HashMap<String, usize> = HashMap::with_capacity(places.rows.len());
    for row in &places.rows {
        let (id, kind) = (cell_str(row, 0), cell_str(row, 1));
        let hash = cell_i64(row, 3).unwrap_or(0);
        let read: Vec<(u8, u32)> = (0..bits)
            .filter_map(|bit| {
                let n = [&reads.each, &latest.each].iter().filter_map(|m| m.get(&(bit, hash))).sum();
                (n > 0).then_some((bit, n))
            })
            .collect();
        at.insert(id.clone(), list.len());
        list.push(Place {
            name: cell_str(row, 2),
            area: area_of(&kind),
            kind: words.id(if kind.is_empty() { NO_TYPE } else { &kind }),
            read_by: read.iter().fold(0, |all, (bit, _)| all | 1_u64 << bit),
            reads: read,
            current: true,
            id,
        });
    }
    drop(kept);

    let mut items: Vec<Item> = Vec::with_capacity(findings.rows.len() + incidents.rows.len());
    let mut judged = 0_i64;
    for row in findings.rows.iter().chain(&incidents.rows) {
        let resource = cell_str(row, 1);
        let place = *at.entry(resource).or_insert_with_key(|id| {
            list.push(Place {
                id: id.clone(),
                name: id.rsplit('/').next().unwrap_or(id).to_string(),
                kind: words.id(NO_TYPE),
                area: AREAS.len() - 1,
                read_by: 0,
                reads: Vec::new(),
                current: false,
            });
            list.len() - 1
        });
        let route = cell_str(row, 7);
        if cell_str(row, 0).starts_with("finding:") && !route.is_empty() {
            judged += 1;
        }
        items.push(Item {
            id: cell_str(row, 0),
            place,
            rule: words.id(&cell_str(row, 2)),
            origin: words.id(&cell_str(row, 3)),
            severity: words.id(&cell_str(row, 4)),
            end: ending(cell_str(row, 5) == "t", &cell_str(row, 11)),
            at: cell_str(row, 6),
            verdict: words.id(if route.is_empty() || route == "compliant" { "none" } else { &route }),
            action: action_step(&cell_str(row, 8), &cell_str(row, 10)),
            action_type: words.id(&cell_str(row, 9)),
        });
    }
    let all_judged = findings.rows.first().and_then(|r| cell_i64(r, 12)).unwrap_or(0);
    let says = says.rows.iter().map(|r| (words.id(&cell_str(r, 0)), cell_str(r, 1))).collect();
    let rules: BTreeSet<u32> = items.iter().map(|i| i.rule).collect();
    let rules: Vec<String> = rules.into_iter().map(|r| words.get(r).to_string()).collect();
    let titles = resolve_rule_display_meta_map(db, &rules).await;
    Ok(Snapshot {
        titles: titles.into_iter().map(|(id, m)| (id, (m.title_ko, m.title_en))).collect(),
        words,
        places: list,
        items,
        sources,
        says,
        counted_share,
        judged_without_record: (all_judged - judged).max(0),
        taken_at: SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()),
    })
}

/// The rows behind the picture, shared by everyone who looks at it within a minute.
pub(crate) async fn snapshot(db: &DbHandle) -> Result<Arc<Snapshot>, String> {
    type Shared = crate::perf_http::SingleflightTtlCache<(u64, bool), Arc<Snapshot>>;
    static KEPT: OnceLock<Shared> = OnceLock::new();
    static UNFINISHED: OnceLock<Shared> = OnceLock::new();
    let kept = KEPT.get_or_init(|| Shared::new(std::time::Duration::from_secs(60), 4));
    let unfinished = UNFINISHED.get_or_init(|| Shared::new(std::time::Duration::from_secs(2), 4));
    let scope = db.cache_scope_key();
    // While the reads are still being counted, an answer is only good until the next step.
    let half = kept
        .get_or_try_load((scope, true), false, || async move {
            match unfinished.get_or_try_load((scope, false), false, || async move { load(db).await.map(Arc::new) }).await {
                Ok(done) if done.counted_share >= 1.0 => Ok(done),
                other => Err(other),
            }
        })
        .await;
    half.or_else(|other| other)
}
