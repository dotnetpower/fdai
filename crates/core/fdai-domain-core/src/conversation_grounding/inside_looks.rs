// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What a person can let FDAI look at once inside a virtual machine or a pod, beside its general state: what uses
//! the processor, what fills the memory and which threads wait, and whether a connection really opens. A model
//! names a look, a process and an address. The commands are fixed, and the person sees them before they agree.

use super::vm_inside::{self, is_service};
use serde_json::{json, Value};

/// The looks. The first one is the general state, which only a machine has.
pub const LOOKS: [&str; 4] = ["state", "cpu", "memory", "reach"];
/// What Azure asks for to run a command in a cluster. It could also change the cluster, so FDAI never holds it.
pub const IN_CLUSTER: &str = "Microsoft.ContainerService/managedClusters/runCommand/action";
/// How long the processor is watched.
pub const CPU_SECONDS: u64 = 60;

/// The tools of a Java process stand in a folder of its user, so they never run with other rights than its own.
/// Finds the process: the one whose command holds the name, or the largest by what `of` measures.
const HEAD: &str = r#"export LC_ALL=C
q() { timeout 25 "$@" 2>/dev/null; }
procs() { for d in /proc/[0-9]*; do p=${d#/proc/}; [ "$p" = "$$" ] && continue; r=$(awk '/^VmRSS/ {print $2}' $d/status 2>/dev/null); [ -n "$r" ] || continue
 if [ -n "$1" ]; then tr '\0' ' ' 2>/dev/null <$d/cmdline | grep -qF -- "$1" || continue; fi; echo "$r $p $(tr ' ' '_' <$d/comm)"; done 2>/dev/null | sort -rn; }
ticks() { sed 's/.*) //' "$1/stat" 2>/dev/null | awk '{print $12 + $13}'; }
java_tool() { u=$(stat -c %u /proc/$p); g=$(stat -c %g /proc/$p); b=$(readlink /proc/$p/exe); b=${b%/*}; for J in "$b/jcmd" "$b/../../bin/jcmd" "$JAVA_HOME/bin/jcmd" "$(command -v jcmd)" ""; do [ -n "$J" ] && [ -x "$J" ] && break; done
 why="no jcmd is beside this Java, so its heap, locks and methods are not known. A JDK image has it, a JRE has not"; [ -n "$J" ] || return 1
 why="this Java runs as another user, and this system cannot run its tools as that user, so its heap, locks and methods are not known"; as true; }
as() { if [ "$(id -u)" = "$u" ]; then q "$@"; else q setpriv --reuid "$u" --regid "$g" --clear-groups --no-new-privs "$@"; fi; }
"#;
// fdai-ignore: fdai-ql/rt-proc-sys-host-mount reason=nothing is mounted, the fixed commands only read the counters of the system
const MEMORY: &str = r#"echo "== most memory: KB, pid, name"; procs '' | head -4
set -- $(procs '{{NAME}}' | head -1); p=$2; n=$3
[ -n "$p" ] || { echo "no process has this name"; exit 0; }
echo "== process $n"; echo "pid $p, $1 KB, $(ls /proc/$p/task | wc -l) threads, $(ls /proc/$p/fd 2>/dev/null | wc -l) open files"
grep -E '^(VmHWM|RssAnon|RssFile|VmSwap)' /proc/$p/status | tr -s '\t ' ' ' | tr '\n' ' '; echo
m=$(cat /sys/fs/cgroup/memory.max 2>/dev/null); [ "${m:-max}" = max ] || echo "limit of this container: $((m/1024)) KB, in use $(( $(cat /sys/fs/cgroup/memory.current)/1024 )) KB"
echo "== threads by state (S and I wait, R runs, D waits for a disk)"; for t in /proc/$p/task/*; do sed 's/.*) //' $t/stat 2>/dev/null | cut -c1; done | sort | uniq -c | tr '\n' ' '; echo
if [ "$n" = java ]; then
 if java_tool; then
  echo "== Java heap"; as "$J" $p GC.heap_info | sed 1d | head -5 | cut -c1-140
  echo "== garbage collection: used % of each part, number and seconds so far"; as "${J%jcmd}jstat" -gcutil $p
  echo "== largest classes: bytes, objects, class"; as "$J" $p GC.class_histogram -all | awk 'NF>3 && /^ *[0-9]+:/ {c=$4; if (c ~ /^\[/) {sub(/^\[+/, "", c); k=substr(c, 1, 1); c=(k == "B" ? "byte" : k == "C" ? "char" : k == "I" ? "int" : k == "J" ? "long" : k == "L" ? substr(c, 2, length(c) - 2) : c) " array"} print $3, $2, c}' | head -8 | cut -c1-120
  echo "== Java threads and locks"; as "$J" $p Thread.print | awk '
   /^"/ {name=substr($0, 2, 40); sub(/[^A-Za-z0-9_#-].*/, "", name)}
   /Thread.State:/ {state[$2]++}
   /- locked </ {l=$3; holds[l]=name}
   /waiting to lock </ {l=$5; waits[l]++; c=$0; sub(/.*\(a /, "", c); sub(/\).*/, "", c); what[l]=c}
   /Java-level deadlock/ {dead=1}
   END {for (s in state) printf "%d %s, ", state[s], s; print ""; if (dead) print "DEADLOCK: threads wait for each other"
    for (l in waits) print waits[l] " threads wait for a lock on " what[l] ", held by " (holds[l] ? holds[l] : "nobody seen")}' | head -8 | cut -c1-200
 else echo "$why"; fi
fi
"#;
const CPU: &str = r#"snap() { for d in /proc/[0-9]*; do echo "${d#/proc/} $(ticks $d)"; done; }
H=$(getconf CLK_TCK 2>/dev/null || echo 100); w='{{NAME}}'
if [ -n "$w" ]; then set -- $(procs "$w" | head -1); p=$2; else p=$({ snap; sleep 3; echo; snap; } | awk 'NF==0 {two=1} NF==2 {if (two) {d=$2-a[$1]; if (($1 in a) && d>m) {m=d; p=$1}} else a[$1]=$2} END {print p}'); fi
[ -n "$p" ] && [ -d /proc/$p ] || { echo "no process has this name, or nothing uses the processor"; exit 0; }
n=$(tr ' ' '_' </proc/$p/comm); echo "== process $n, pid $p, {{SECONDS}} seconds, $(grep -c ^processor /proc/cpuinfo) processors"
threads() { for t in /proc/$p/task/*; do echo "${t##*/} $(ticks $t) $(tr ' ' '_' <$t/comm)"; done 2>/dev/null; }
A=$(threads); a=$(ticks /proc/$p); how=threads
if [ "$n" = java ] && java_tool; then how=java
 echo "== methods that run, share of 20 samples"
 i=0; while [ $i -lt 20 ]; do as "$J" $p Thread.print; i=$((i+1)); sleep 2.7; done | awk '
  /^"/ {run=0; first=""; own=0} /State: RUNNABLE/ {run=1}
  run && /^[ \t]+at / {m=$2; sub(/\(.*/, "", m); sub(/^.*\//, "", m)
   if (first == "") {first=m; if (m ~ /(socketRead0|socketAccept|epollWait|EPoll.wait|poll0|accept0|Net.poll|Net.accept|read0|readBytes|KQueue.poll|waitFor|waitForProcessExit0|waitForReferencePendingList)$/) {run=0; next} top[m]++; all++}
   if (!own && m !~ /^(java|javax|jdk|sun|com\.sun|kotlin|scala)\./) {own=1; app[m]++}}
  END {if (!all) print "no Java thread was running in any sample"; for (m in top) printf "%d%% runs in %s\n", 100*top[m]/all, m; for (m in app) printf "%d%% called from %s\n", 100*app[m]/all, m}' | sort -rn | head -14 | cut -c1-160
elif command -v perf >/dev/null && [ "$(id -u)" = 0 ]; then how=perf
 echo "== functions that run, share of the samples"
 perf record -q -F 49 -g -p $p -o - -- sleep {{SECONDS}} 2>/dev/null | perf report -q -i - --no-children -g none --stdio --sort symbol,dso 2>/dev/null | grep '%' | head -12 | cut -c1-140
else sleep {{SECONDS}}; fi
z=$(ticks /proc/$p); [ -n "$z" ] || { echo "the process ended while it was watched"; exit 0; }
echo "== whole process"; echo "$(( (z-a)*100/H/{{SECONDS}} ))% of one processor"
echo "== threads: % of one processor, name, id"; { echo "$A"; echo; threads; } | awk -v h=$H 'NF==0 {two=1} NF==3 {if (two) {d=$2-a[$1]; if (d>0) printf "%.1f %s %s\n", d*100/h/{{SECONDS}}, $3, $1} else a[$1]=$2}' | sort -rn | head -6
[ $how = threads ] && [ "$n" = java ] && echo "$why"; [ $how = threads ] && echo "the names of functions need perf, or jcmd for Java. Neither is here, so only threads are known"
true
"#;
// Only packets that open or end a connection, and never what is in them: other programs use the same address.
// fdai-ignore: fdai-ql/attck-reverse-shell-socket reason=the fixed test only opens and closes a connection, no shell is joined to it, and the host and port are checked
const REACH: &str = r#"export LC_ALL=C; H='{{HOST}}'; N={{PORT}}
I=$( { getent ahostsv4 "$H" || nslookup "$H"; } 2>/dev/null | awk '/^[0-9]+\./ {print $1} /^Address/ && $NF ~ /^[0-9.]+$/ {print $NF}' | sort -u | head -4)
echo "== addresses of $H"; echo ${I:-the name has no address here}
echo "== way out"; ip route get "$(echo "$I" | head -1)" 2>/dev/null | head -1
try() { if command -v bash >/dev/null; then timeout 5 bash -c "exec 3<>/dev/tcp/$H/$N" 2>&1; elif command -v nc >/dev/null; then timeout 6 nc -z -w 5 "$H" "$N" 2>&1; else timeout 5 python3 -c "import socket; socket.create_connection(('$H', $N), 5)" 2>&1; fi; }
echo "== connection to port $N, 3 tries"
for i in 1 2 3; do s=$(date +%s%N); e=$(try); c=$?; t=$(( ($(date +%s%N)-s)/1000000 )); case $c in 0) echo "try $i: connected in $t ms";; 124|143) echo "try $i: no answer in 5 seconds";; 127) echo "try $i: not tested, this system has no bash, nc or python3";; *) e=$(echo "$e" | tail -1 | sed 's/.*: //' | cut -c1-80); echo "try $i: failed after $t ms: ${e:-refused or not reachable}";; esac; done
if [ "$(id -u)" = 0 ] && command -v tcpdump >/dev/null && [ -n "$I" ]; then echo "== packets of one more try"; { sleep 1; try >/dev/null 2>&1; } & timeout 8 tcpdump -tnni any -s 96 -c 14 "host $(echo "$I" | head -1) and tcp port $N and tcp[tcpflags] & (tcp-syn|tcp-rst|tcp-fin) != 0" 2>/dev/null | grep -v '^enP' | sed 's/\(, length [0-9]*\).*/\1/' | cut -c1-150; wait; fi
true
"#;
const WINDOWS_HEAD: &str = r#"$ErrorActionPreference='SilentlyContinue'; $ProgressPreference='SilentlyContinue'
"#;
const WINDOWS_MEMORY: &str = r#""== most memory MB"; Get-Process | Sort-Object WS -Descending | Select-Object -First 4 | ForEach-Object { "$($_.Name) $([int]($_.WS/1MB))" }
$p=Get-Process | Where-Object { $_.Name -like '{{NAME}}*' } | Sort-Object WS -Descending | Select-Object -First 1
if (-not $p) { "no process has this name"; return }
"== process $($p.Name)"; "pid $($p.Id), $([int]($p.WS/1MB)) MB, of its own $([int]($p.PrivateMemorySize64/1MB)) MB, $($p.Threads.Count) threads, $($p.HandleCount) handles"
"== threads by state"; $p.Threads | Group-Object { "$($_.ThreadState) $($_.WaitReason)" } | Sort-Object Count -Descending | Select-Object -First 6 | ForEach-Object { "$($_.Count) $($_.Name)" }
"== .NET memory"; (Get-Counter "\.NET CLR Memory($($p.Name))\*").CounterSamples | Where-Object { $_.Path -match 'bytes in all heaps|gen 2 heap size|large object heap size|time in gc|gen 2 collections' } | ForEach-Object { "$(($_.Path -split '\\')[-1]): $([int64]$_.CookedValue)" }
"#;
const WINDOWS_CPU: &str = r#"$n='{{NAME}}'; $a=@{}; Get-Process | ForEach-Object { $a[$_.Id]=$_.TotalProcessorTime.TotalSeconds }
if ($n) { $p=Get-Process | Where-Object { $_.Name -like "$n*" } | Sort-Object CPU -Descending | Select-Object -First 1 } else { Start-Sleep 3; $p=Get-Process | Where-Object { $a.ContainsKey($_.Id) -and $_.Id -ne $PID } | Sort-Object { $_.TotalProcessorTime.TotalSeconds-$a[$_.Id] } -Descending | Select-Object -First 1 }
if (-not $p) { "no process has this name"; return }
$t=@{}; $p.Threads | ForEach-Object { $t[$_.Id]=$_.TotalProcessorTime.TotalSeconds }; $b=$p.TotalProcessorTime.TotalSeconds; Start-Sleep {{SECONDS}}; $p=Get-Process -Id $p.Id
"== process $($p.Name), pid $($p.Id), {{SECONDS}} seconds, $($env:NUMBER_OF_PROCESSORS) processors"; "$([math]::Round(($p.TotalProcessorTime.TotalSeconds-$b)*100/{{SECONDS}},1))% of one processor"
"== threads: % of one processor, state, id"; $p.Threads | Where-Object { $t.ContainsKey($_.Id) } | Sort-Object { $_.TotalProcessorTime.TotalSeconds-$t[$_.Id] } -Descending | Select-Object -First 6 | ForEach-Object { "$([math]::Round(($_.TotalProcessorTime.TotalSeconds-$t[$_.Id])*100/{{SECONDS}},1)) $($_.ThreadState) $($_.Id)" }
"the names of functions are not known this way on Windows, only threads"
"#;
const WINDOWS_REACH: &str = r#"$h='{{HOST}}'; $q={{PORT}}
"== addresses of $h"; $i=@(if ($h -match '^[\d.]+$') { $h } else { Resolve-DnsName $h -Type A | Where-Object IPAddress | Select-Object -ExpandProperty IPAddress -First 4 }); if ($i) { $i -join ' ' } else { 'the name has no address here' }
"== way out"; if ($i) { Find-NetRoute -RemoteIPAddress $i[0] | Where-Object NextHop | Select-Object -First 1 | ForEach-Object { "$($_.DestinationPrefix) next hop $($_.NextHop)" } }
"== connection to port $q, 3 tries"
1..3 | ForEach-Object { $k=$_; $c=[Net.Sockets.TcpClient]::new(); $s=[Diagnostics.Stopwatch]::StartNew(); try { if ($c.ConnectAsync($h,$q).Wait(5000)) { "try $($k): connected in $($s.ElapsedMilliseconds) ms" } else { "try $($k): no answer in 5 seconds" } } catch { "try $($k): failed after $($s.ElapsedMilliseconds) ms: $($_.Exception.GetBaseException().Message)" } finally { $c.Dispose() } }
"#;

/// A name of a host or an IPv4 address that is safe between quotes.
#[must_use]
pub fn is_host(name: &str) -> bool {
    (1..=253).contains(&name.len()) && name.split('.').all(|part| (1..=63).contains(&part.len()) && !part.starts_with('-') && !part.ends_with('-') && part.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c)))
}

fn is_cluster(target: &str) -> bool {
    target.to_ascii_lowercase().contains("/managedclusters/")
}

/// The fields of one look apart from its target, each of them safe to stand in the commands. Everything that a
/// model or a browser sends passes here.
///
/// # Errors
/// What is wrong, in words for the model.
pub fn checked(ask: &Value) -> Result<Value, String> {
    let text = |key: &str| ask[key].as_str().unwrap_or("").trim().to_string();
    let (service, pod, namespace, container, mut look) = (text("service"), text("pod"), text("namespace"), text("container"), text("look"));
    if !service.is_empty() && !is_service(&service) {
        return Err(String::from("service must be the plain name of one service or process, such as nginx, java or W3SVC"));
    }
    if [&pod, &namespace, &container].iter().any(|name| !name.is_empty() && (name.contains('_') || !is_host(name))) {
        return Err(String::from("pod, namespace and container must be plain names of Kubernetes"));
    }
    if look.is_empty() {
        look = String::from(if pod.is_empty() { "state" } else { "memory" });
    }
    if !LOOKS.contains(&look.as_str()) || (look == "state" && !pod.is_empty()) {
        return Err(String::from("look must be state (only of a machine), cpu, memory or reach"));
    }
    let mut out = json!({"look": look, "service": service});
    if !pod.is_empty() {
        out["pod"] = json!(pod);
        out["namespace"] = json!(if namespace.is_empty() { "default" } else { &namespace });
        out["container"] = json!(container);
    }
    if look == "reach" {
        let (to, host) = (text("to"), text("host"));
        let port = ask["port"].as_u64().or_else(|| text("port").parse().ok()).unwrap_or(443);
        if !(1..=65_535).contains(&port) || to.is_empty() {
            return Err(String::from("reach needs \"to\" (the name or full id of a resource, the name of a host or an IPv4 address) and \"port\" from 1 to 65535"));
        }
        let plain_id = to.starts_with('/') && to.len() < 400 && to.chars().all(|c| c.is_ascii_alphanumeric() || "/-_.()".contains(c));
        if !is_host(&to) && !plain_id || !host.is_empty() && !is_host(&host) {
            return Err(String::from("\"to\" must be the name or full id of a resource, the name of a host or an IPv4 address"));
        }
        out["to"] = json!(to);
        out["host"] = json!(host);
        out["port"] = json!(port);
    }
    Ok(out)
}

/// The commands as they run. `ask` has passed [`checked`]. A pod is reached through its cluster.
#[must_use]
pub fn commands(target: &str, windows: bool, ask: &Value) -> String {
    let text = |key: &str| ask[key].as_str().unwrap_or("");
    let service = text("service");
    let filled = |body: &str| body.replace("{{NAME}}", service).replace("{{SECONDS}}", &CPU_SECONDS.to_string()).replace("{{HOST}}", text("host")).replace("{{PORT}}", &ask["port"].as_u64().unwrap_or(443).to_string());
    let body = match (text("look"), windows) {
        ("memory", false) => format!("{HEAD}{}", filled(MEMORY)),
        ("memory", true) => format!("{WINDOWS_HEAD}{}", filled(WINDOWS_MEMORY)),
        ("cpu", false) => format!("{HEAD}{}", filled(CPU)),
        ("cpu", true) => format!("{WINDOWS_HEAD}{}", filled(WINDOWS_CPU)),
        ("reach", false) => filled(REACH),
        ("reach", true) => format!("{WINDOWS_HEAD}{}", filled(WINDOWS_REACH)),
        _ => vm_inside::commands(windows, service),
    };
    if !is_cluster(target) {
        return body;
    }
    let container = match text("container") {
        "" => String::new(),
        name => format!(" -c '{name}'"),
    };
    format!("kubectl exec -i -n '{}' '{}'{container} -- sh -s <<'END_OF_FDAI'\n{body}END_OF_FDAI\n", text("namespace"), text("pod"))
}

/// How a test of a connection ended: how many of the tries connected, and how many were made.
#[must_use]
pub fn tries(lines: &[String]) -> (usize, usize) {
    let made = lines.iter().filter(|line| line.starts_with("try ") && !line.contains("not tested"));
    (made.clone().filter(|line| line.contains(": connected in ")).count(), made.count())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLUSTER: &str = "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-a/providers/Microsoft.ContainerService/managedClusters/aks-a";

    #[test]
    fn only_plain_names_and_known_looks_pass() {
        assert_eq!(checked(&json!({})).unwrap(), json!({"look": "state", "service": ""}));
        assert_eq!(checked(&json!({"pod": "web-1"})).unwrap(), json!({"look": "memory", "service": "", "pod": "web-1", "namespace": "default", "container": ""}));
        assert_eq!(checked(&json!({"look": "reach", "to": "db.example.com", "port": "1433"})).unwrap()["port"], 1433);
        for bad in [
            json!({"service": "a'; reboot"}), json!({"look": "shell"}), json!({"look": "state", "pod": "web-1"}), json!({"look": "cpu", "pod": "a b"}), json!({"look": "cpu", "pod": "-h"}),
            json!({"look": "cpu", "pod": "a", "namespace": "$(id)"}), json!({"look": "reach"}), json!({"look": "reach", "to": "a'b"}), json!({"look": "reach", "to": "a", "host": "x;y"}), json!({"look": "reach", "to": "a", "port": 70_000}),
        ] {
            assert!(checked(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_commands_read_and_change_nothing() {
        for look in &LOOKS[1..] {
            let ask = checked(&json!({"look": look, "service": "shop", "to": "10.0.0.4", "host": "10.0.0.4", "port": 5432})).unwrap();
            for windows in [false, true] {
                let text = commands("vm", windows, &ask);
                assert!(!text.contains("{{"), "{text}");
                let low = text.replace("2>/dev/null", "").replace(">/dev/null", "").replace("3<>/dev/tcp", "").replace("--no-new-privs", "").to_lowercase();
                for word in ["rm ", "systemctl", "set-", "remove-", "restart-", "stop-", "new-", "> /", ">>", "tee ", "curl", "wget", "invoke-", "kill", "gc.run", " -o /", "mktemp"] {
                    assert!(!low.contains(word), "{look} {word}");
                }
            }
        }
    }

    #[test]
    fn a_pod_is_reached_through_its_cluster() {
        let ask = checked(&json!({"look": "memory", "pod": "web-1", "namespace": "shop", "container": "app", "service": "java"})).unwrap();
        let text = commands(CLUSTER, false, &ask);
        assert!(text.starts_with("kubectl exec -i -n 'shop' 'web-1' -c 'app' -- sh -s <<'END_OF_FDAI'\n") && text.ends_with("true\nEND_OF_FDAI\n") || text.ends_with("fi\nEND_OF_FDAI\n"), "{text}");
    }

    #[test]
    fn the_tries_of_a_connection_are_counted() {
        let of = |lines: &[&str]| tries(&lines.iter().map(|line| (*line).to_string()).collect::<Vec<_>>());
        assert_eq!(of(&["try 1: connected in 3 ms", "try 2: no answer in 5 seconds", "try 3: failed after 1 ms: Connection refused"]), (1, 3));
        assert_eq!(of(&["try 1: not tested, this system has no bash, nc or python3"]), (0, 0));
    }
}
