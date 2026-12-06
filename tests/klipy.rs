//! Klipy URL building, response parsing, fallbacks and error messages. No network.

use gif_search::klipy::{HttpSource, KlipyError, parse_search_response};

#[test]
fn the_search_url_encodes_the_key_and_query() {
    let source = HttpSource::new("key/with slash");

    assert_eq!(
        source.request_url("cats & dogs", 2, 24),
        "https://api.klipy.com/api/v1/key%2Fwith%20slash/gifs/search?q=cats%20%26%20dogs&per_page=24&page=2"
    );
}

#[test]
fn the_user_agent_carries_the_app_version() {
    assert_eq!(
        HttpSource::user_agent(),
        format!("gif-search/{}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn mixed_types_keep_only_gifs_and_skip_incomplete_items() {
    let page = parse_search_response(include_str!("fixtures/mixed.json")).unwrap();

    assert_eq!(
        page.items.len(),
        2,
        "sticker, missing sm, no id, no title dropped"
    );
    assert_eq!(page.items[0].id, "1");
    assert_eq!(page.items[0].title, "Cat");
    assert_eq!(page.items[1].id, "2");
    assert!(page.has_next, "has_next comes from the payload");
}

#[test]
fn the_thumbnail_is_sm_and_the_copy_target_is_md() {
    let page = parse_search_response(include_str!("fixtures/mixed.json")).unwrap();
    let first = &page.items[0];

    assert_eq!(first.thumb.url, "https://cdn.example/sm1.gif");
    assert_eq!((first.thumb.width, first.thumb.height), (220, 160));
    assert_eq!(first.copy.url, "https://cdn.example/md1.gif");
    assert_eq!((first.copy.width, first.copy.height), (480, 350));
}

#[test]
fn the_copy_target_falls_back_to_sm_and_never_hd() {
    let page = parse_search_response(include_str!("fixtures/mixed.json")).unwrap();
    let second = &page.items[1];

    assert_eq!(second.copy.url, "https://cdn.example/sm2.gif");
    assert_eq!(second.thumb.url, "https://cdn.example/sm2.gif");
    assert!(!second.copy.url.contains("hd"));
}

#[test]
fn the_copy_targets_reported_size_is_kept_and_optional() {
    let page = parse_search_response(include_str!("fixtures/mixed.json")).unwrap();

    assert_eq!(
        page.items[0].copy.size,
        Some(421888),
        "md's size, not sm's or hd's"
    );
    assert_eq!(
        page.items[1].copy.size, None,
        "a result without a size stays valid"
    );
}

#[test]
fn missing_urls_fallback_or_skip_as_specified() {
    let page = parse_search_response(include_str!("fixtures/incomplete.json")).unwrap();

    assert_eq!(page.items.len(), 1, "the item without an sm url is skipped");
    let survivor = &page.items[0];
    assert_eq!(survivor.id, "11");
    assert_eq!(
        survivor.copy.url, "https://cdn.example/sm11.gif",
        "an md without a url falls back to sm"
    );
    assert!(!page.has_next);
}

#[test]
fn an_item_with_a_wrong_typed_field_is_skipped_not_the_page() {
    let page = parse_search_response(include_str!("fixtures/wrong_types.json")).unwrap();

    let ids: Vec<&str> = page.items.iter().map(|item| item.id.as_str()).collect();
    assert_eq!(ids, ["22"], "only the well-typed item survives");
    assert!(page.has_next, "the page itself still parses");
}

#[test]
fn an_empty_page_is_not_an_error() {
    let page = parse_search_response(include_str!("fixtures/empty.json")).unwrap();
    assert!(page.items.is_empty());
    assert!(!page.has_next);
}

#[test]
fn has_next_is_never_inferred_from_the_item_count() {
    let two_items_no_next = r#"{
        "data": {
            "has_next": false,
            "data": [
                {"id":"a","title":"A","type":"gif","file":{"sm":{"gif":{"url":"https://x/a.gif","width":1,"height":1}}}},
                {"id":"b","title":"B","type":"gif","file":{"sm":{"gif":{"url":"https://x/b.gif","width":1,"height":1}}}}
            ]
        }
    }"#;

    let page = parse_search_response(two_items_no_next).unwrap();

    assert_eq!(page.items.len(), 2);
    assert!(!page.has_next);
}

#[test]
fn malformed_json_is_a_readable_error() {
    let error = parse_search_response("{not json").unwrap_err();

    assert!(error.to_string().contains("invalid"), "{error}");
}

#[test]
fn http_errors_are_readable_and_never_contain_the_api_key() {
    let source = HttpSource::new("super-secret-key");
    let key = "super-secret-key";

    let url = source.request_url("cats", 1, 24);
    assert!(
        url.contains("super%2Dsecret%2Dkey"),
        "key is percent-encoded in the URL: {url}"
    );
    assert!(!KlipyError::http(500).to_string().contains(key));
    assert!(
        !parse_search_response("nope")
            .unwrap_err()
            .to_string()
            .contains(key)
    );
    assert!(KlipyError::http(500).to_string().contains("500"));
}
