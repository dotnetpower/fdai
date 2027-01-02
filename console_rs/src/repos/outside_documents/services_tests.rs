// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(clippy::expect_used)]

use super::*;
use crate::repos::repository_documents::FakeServer as Fake;

const WEB: &str = "/wiki.example.com";

fn place(kind: &str, address: &str) -> Place {
    Place::parse(kind, address, "", false).expect("place")
}

async fn read_at(fake: &Fake, place: &Place, known: &Known) -> Result<Reading, &'static str> {
    read(place, "me:secret", Some(&fake.base), known).await
}

fn long(text: &str) -> String {
    format!("{text} {}", "Restart the pump and look at the gauge. ".repeat(3))
}

#[test]
fn a_place_is_read_from_the_address_of_the_browser() {
    let confluence = place("confluence", "https://acme.atlassian.net/wiki/spaces/OPS/pages/123/Disk+full?x=1");
    assert_eq!((confluence.path.as_str(), confluence.address().as_str()), ("OPS", "https://acme.atlassian.net/wiki/spaces/OPS"));
    let share = Place::parse("sharepoint", "https://acme.sharepoint.com/sites/Ops/Shared%20Documents/Forms/AllItems.aspx", " /Run books/ ", true).expect("site");
    assert_eq!((share.path.as_str(), share.folder.as_str(), share.below), ("/sites/Ops", "Run books", false));
    assert_eq!(place("notion", "").address(), "https://www.notion.so");
    // What is stored is read the same way again.
    for one in [&confluence, &share, &place("web", "https://wiki.example.com/a?b=1")] {
        assert_eq!(Place::parse(one.kind.id(), &one.address(), &one.folder, one.below).as_ref(), Ok(one));
    }
    for (kind, address, folder, why) in [
        ("confluence", "https://acme.example.com/wiki/spaces/OPS", "", "source_space_invalid"),
        ("confluence", "https://acme.atlassian.net/wiki/home", "", "source_space_invalid"),
        ("sharepoint", "https://acme-admin.sharepoint.com/sites/Ops", "", "source_site_invalid"),
        ("sharepoint", "https://acme.sharepoint.com/", "", "source_site_invalid"),
        ("sharepoint", "https://acme.sharepoint.com/sites/Ops", "a/../b", "source_folder_invalid"),
        ("web", "http://wiki.example.com", "", "source_address_invalid"),
        ("web", "https://127.0.0.1/", "", "source_address_invalid"),
        ("wiki", "https://wiki.example.com", "", "source_kind_unknown"),
    ] {
        assert_eq!(Place::parse(kind, address, folder, false), Err(why), "{address}");
    }
}

#[test]
fn only_pages_of_the_same_host_below_the_address_are_followed() {
    let at = "/run/start.html";
    for (link, want) in [
        ("disk.html#top", Some("/run/disk.html")), ("../other", Some("/other")), ("/run/a/", Some("/run/a/")), ("https://Wiki.example.com/run/b?x=1", Some("/run/b")),
        ("https://elsewhere.example.com/run/b", None), ("//elsewhere.example.com/run", None), ("mailto:me@example.com", None), ("javascript:alert(1)", None), ("http://wiki.example.com/run/b", None),
        ("https://wiki.example.com.evil.example/run", None),
    ] {
        assert_eq!(on_this_host(link, "wiki.example.com", at).as_deref(), want, "{link}");
    }
    assert!(is_below("/run/disk.html", at) && is_below("/docs/a/b", "/docs/") && is_below("/a", "/"));
    assert!(!is_below("/other", at) && !is_below("/docs-old/a", "/docs") && !is_below("/run/picture.png", at) && !is_below(at, at));
}

#[tokio::test]
async fn an_address_that_opens_by_itself_is_never_kept() {
    for shared in ["sig=abc", "a=1&X-Amz-Signature=abc", "access_token=abc", "code=abc", "apiKey=abc", "key=0123456789", "s%69g=abc", "d=Zm9vYmFyMTIzNDU2Nzg5MGFiYw", "Zm9vYmFyMTIzNDU2Nzg5MGFiYw"] {
        assert_eq!(Place::parse("web", &format!("https://wiki.example.com/a?{shared}"), "", false), Err("source_address_has_key"), "{shared}");
    }
    for plain in ["", "pageId=123456", "title=Disk_full", "spaceKey=OPS&title=Disk", "design=1", "keyword=disk", "title=What+to+do+when+disk+2+is+full"] {
        assert!(Place::parse("web", &format!("https://wiki.example.com/a?{plain}"), "", false).is_ok(), "{plain}");
    }
    let fake = Fake::start().await;
    fake.answer(&format!("{WEB}/doc"), 302, "https://wiki.example.com/files/disk.txt?sig=abc123");
    fake.answer(&format!("{WEB}/files/disk.txt?sig=abc123"), 200, format!("<html><body><p>{}</p></body></html>", long("Clean up.")));
    let read = read_at(&fake, &place("web", "https://wiki.example.com/doc"), &Known::new()).await.expect("page");
    assert_eq!((read.pages[0].title.as_str(), read.pages[0].link.as_str()), ("https://wiki.example.com/doc", "https://wiki.example.com/doc"));
    assert!(!format!("{read:?}").contains("abc123"), "{read:?}");
}

#[tokio::test]
async fn a_web_page_and_the_pages_below_it_are_read() {
    let fake = Fake::start().await;
    fake.answer(&format!("{WEB}/run/"), 200, format!("<html><head><title>Runbooks</title></head><body><nav>menu</nav><p>{}</p><a href='disk'>d</a><a href='gone'>g</a><a href='/other'>o</a><a href='https://elsewhere.example.com/run/x'>x</a></body></html>", long("All.")));
    fake.answer(&format!("{WEB}/run/disk"), 301, "https://wiki.example.com/run/disk/");
    fake.answer(&format!("{WEB}/run/disk/"), 200, format!("<html><body><h1>Disk full</h1><p>{}</p></body></html>", long("Clean up.")));
    let mut one = place("web", "https://wiki.example.com/run/");
    let alone = read_at(&fake, &one, &Known::new()).await.expect("page");
    assert_eq!((alone.pages.len(), alone.name.as_str(), alone.left_out), (1, "Runbooks", 0));
    one.below = true;
    let all = read_at(&fake, &one, &Known::new()).await.expect("pages");
    let found: Vec<(&str, &str)> = all.pages.iter().map(|page| (page.title.as_str(), page.link.as_str())).collect();
    assert_eq!(found, [("Runbooks", "https://wiki.example.com/run/"), ("Disk full", "https://wiki.example.com/run/disk/")]);
    assert_eq!(all.left_out, 1, "the link that leads nowhere");
    assert!(!fake.asked.lock().expect("lock").iter().any(|asked| asked.contains("elsewhere") || asked.contains("/other") || asked.contains("secret")));

    for (status, answer, want) in [
        (302, "https://login.example.com/?next=x", "source_needs_sign_in"), (302, "https://elsewhere.example.com/x", "source_moved"), (302, "http://169.254.169.254/metadata", "source_moved"),
        (200, "<html><body><div id=app></div></body></html>", "source_empty"), (403, "", "source_no_access"), (404, "", "source_not_found"), (503, "", "source_unreachable"),
    ] {
        fake.answer(&format!("{WEB}/one"), status, answer);
        assert_eq!(read_at(&fake, &place("web", "https://wiki.example.com/one"), &Known::new()).await.expect_err("refused"), want, "{status} {answer}");
    }
    fake.answer_bytes(&format!("{WEB}/one"), vec![0xff, 0xd8, 0xff, 0xe0, 0x90, 0x81]);
    assert_eq!(read_at(&fake, &place("web", "https://wiki.example.com/one"), &Known::new()).await.expect_err("a picture"), "source_unreadable");
}

#[tokio::test]
async fn notion_brings_the_shared_pages_and_reads_a_changed_one_only() {
    let fake = Fake::start().await;
    let page = |id: &str, title: &str, at: &str| json!({ "id": id, "url": format!("https://www.notion.so/{id}"), "last_edited_time": at, "properties": { "Name": { "type": "title", "title": [{ "plain_text": title }] } } });
    fake.answer("/api.notion.com/v1/search", 200, json!({ "results": [page("a1", "On call", "t1"), page("b2", "Backup", "t1"), { "id": "c3", "in_trash": true }], "has_more": false }));
    fake.answer("/api.notion.com/v1/pages/a1/markdown", 200, json!({ "markdown": "# On call\nCall the second line." }));
    let reading = read_at(&fake, &place("notion", ""), &Known::from([(String::from("b2"), String::from("t1"))])).await.expect("pages");
    assert_eq!(reading.pages.iter().map(|page| (page.title.as_str(), page.text.is_some())).collect::<Vec<_>>(), [("On call", true), ("Backup", false)]);
    assert!(fake.asked.lock().expect("lock").iter().all(|asked| asked.ends_with("Bearer me:secret")));
    fake.answer("/api.notion.com/v1/search", 200, json!({ "results": [], "has_more": false }));
    assert_eq!(read_at(&fake, &place("notion", ""), &Known::new()).await, Err("source_nothing_shared"));
    fake.answer("/api.notion.com/v1/search", 401, "");
    assert_eq!(read_at(&fake, &place("notion", ""), &Known::new()).await, Err("source_sign_in_refused"));
}

#[tokio::test]
async fn confluence_brings_the_pages_of_one_space() {
    let fake = Fake::start().await;
    let site = "/acme.atlassian.net/wiki";
    fake.answer(&format!("{site}/api/v2/spaces?keys=OPS"), 200, json!({ "results": [{ "id": "77", "name": "Operations" }] }));
    fake.answer(&format!("{site}/api/v2/spaces/77/pages?status=current&body-format=storage&sort=-modified-date&limit=40"), 200, json!({ "results": [
        { "id": "5", "title": "Disk full", "version": { "number": 3 }, "body": { "storage": { "value": format!("<p>{}</p>", long("Clean &amp; restart.")) } }, "_links": { "webui": "/spaces/OPS/pages/5" } },
        { "id": "6", "title": "Empty", "version": { "number": 1 }, "body": { "storage": { "value": "" } } },
    ], "_links": { "next": "/wiki/api/v2/spaces/77/pages?cursor=x" } }));
    let reading = read_at(&fake, &place("confluence", "https://acme.atlassian.net/wiki/spaces/OPS"), &Known::new()).await.expect("pages");
    assert_eq!((reading.name.as_str(), reading.pages.len(), reading.left_out, reading.more), ("Operations", 1, 1, true));
    let page = &reading.pages[0];
    assert_eq!((page.version.as_str(), page.link.as_str()), ("3", "https://acme.atlassian.net/wiki/spaces/OPS/pages/5"));
    assert!(page.text.as_deref().is_some_and(|text| text.starts_with("Clean & restart.")));
    assert!(fake.asked.lock().expect("lock")[0].ends_with("Basic bWU6c2VjcmV0"));
    fake.answer(&format!("{site}/api/v2/spaces?keys=OPS"), 200, json!({ "results": [] }));
    assert_eq!(read_at(&fake, &place("confluence", "https://acme.atlassian.net/wiki/spaces/OPS"), &Known::new()).await, Err("source_space_unknown"));
}

#[tokio::test]
async fn sharepoint_reads_files_and_keeps_its_token_to_itself() {
    let fake = Fake::start().await;
    let graph = "/graph.microsoft.com/v1.0";
    let list = |at: &str| format!("{graph}/sites/acme.sharepoint.com,1,2/drive/{at}/children?$select=id,name,size,eTag,webUrl,file,folder&$top=200");
    fake.answer(&format!("{graph}/sites/acme.sharepoint.com:/sites/Ops?$select=id,displayName"), 200, json!({ "id": "acme.sharepoint.com,1,2", "displayName": "Ops team" }));
    fake.answer(&list("root:/Run%20books:"), 200, json!({ "value": [
        { "id": "F1", "name": "Network", "folder": {} },
        { "id": "A!1", "name": "Disk.md", "size": 20, "eTag": "e1", "webUrl": "https://acme.sharepoint.com/Disk.md", "file": {} },
        { "id": "A!2", "name": "Picture.png", "size": 20, "eTag": "e1", "file": {} },
        { "id": "A!3", "name": "Broken.docx", "size": 20, "eTag": "e1", "file": {} },
        { "id": "A!4", "name": "Huge.pdf", "size": 99_000_000, "eTag": "e1", "file": {} },
    ] }));
    fake.answer(&list("items/F1"), 200, json!({ "value": [{ "id": "B1", "name": "VPN.txt", "size": 20, "eTag": "e7", "webUrl": "https://acme.sharepoint.com/VPN.txt", "file": {} }] }));
    fake.answer(&format!("{graph}/sites/acme.sharepoint.com,1,2/drive/items/A!1/content"), 302, "https://acme.sharepoint.com/download?ticket=1");
    fake.answer("/acme.sharepoint.com/download?ticket=1", 200, "# Disk\nClean up.");
    fake.answer(&format!("{graph}/sites/acme.sharepoint.com,1,2/drive/items/A!3/content"), 200, "no zip");
    let share = Place::parse("sharepoint", "https://acme.sharepoint.com/sites/Ops", "Run books", false).expect("site");
    let reading = read_at(&fake, &share, &Known::from([(String::from("B1"), String::from("e7"))])).await.expect("files");
    assert_eq!(reading.pages.iter().map(|page| (page.title.as_str(), page.text.as_deref())).collect::<Vec<_>>(), [("Disk", Some("# Disk\nClean up.")), ("VPN", None)]);
    assert_eq!((reading.name.as_str(), reading.left_out), ("Ops team", 2));
    let asked = fake.asked.lock().expect("lock").clone();
    assert!(asked.iter().any(|one| one == "/acme.sharepoint.com/download?ticket=1 -"), "the token stays with Graph: {asked:?}");

    fake.answer(&format!("{graph}/sites/acme.sharepoint.com,1,2/drive/items/A!1/content"), 302, "https://elsewhere.example.com/x");
    assert_eq!(read_at(&fake, &share, &Known::new()).await, Err("source_moved"));
    fake.answer(&list("root:/Run%20books:"), 404, "");
    assert_eq!(read_at(&fake, &share, &Known::new()).await, Err("source_folder_unknown"));
}
