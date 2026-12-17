use super::*;
use librespot_protocol::playlist4_external::{Item, ListAttributes, ListItems, MetaItem};
use protobuf::MessageField;

#[test]
fn playlist_names_follow_rootlist_positions_across_pages() {
    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    let playlist = "spotify:playlist:0000000000000000000001";
    let make_page = |offset, rows: &[(&str, &str)]| SelectedListContent {
        contents: MessageField::some(ListItems {
            pos: Some(offset),
            truncated: Some(true),
            items: rows
                .iter()
                .map(|(uri, _)| Item {
                    uri: Some((*uri).into()),
                    ..Default::default()
                })
                .collect(),
            meta_items: rows
                .iter()
                .map(|(_, title)| MetaItem {
                    owner_username: Some("other-owner".into()),
                    attributes: MessageField::some(ListAttributes {
                        name: Some((*title).into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }),
        ..Default::default()
    };

    let first = make_page(
        0,
        &[("spotify:start-group:folder", "Folder"), (playlist, "Mix")],
    );
    let second = make_page(2, &[(playlist, "Duplicate")]);
    append_playlists(&first, "tester", &mut seen, &mut entries);
    append_playlists(&second, "tester", &mut seen, &mut entries);

    assert_eq!(next_offset(&first, 0).unwrap(), 2);
    assert!(next_offset(&first, 2).is_err());
    assert_eq!(next_offset(&second, 2).unwrap(), 3);
    assert!(next_offset(&make_page(3, &[]), 3).is_err());

    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].uri, playlist);
    assert_eq!(entries[0].title.as_deref(), Some("Mix"));
    assert!(!entries[0].can_edit);
}

#[test]
fn playlist_removal_targets_the_selected_occurrence_at_its_absolute_position() {
    let uri = "spotify:track:0000000000000000000001";
    let page = SelectedListContent {
        contents: MessageField::some(ListItems {
            pos: Some(300),
            truncated: Some(false),
            items: [uri, "spotify:episode:0000000000000000000002", uri]
                .into_iter()
                .map(|uri| Item {
                    uri: Some(uri.into()),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }),
        ..Default::default()
    };
    let mut occurrence = 1;
    assert_eq!(
        edit::position(&page, uri, &mut occurrence).unwrap(),
        Some(302)
    );
    let operation = edit::playlist_operation(uri, Some(302));
    assert_eq!(operation.rem.from_index(), 302);
    assert_eq!(operation.rem.length(), 1);
    assert!(operation.rem.items_as_key());
    assert_eq!(operation.rem.items[0].uri(), uri);
}

#[test]
fn playlist_add_targets_one_item_at_the_end() {
    let uri = "spotify:track:0000000000000000000001";
    let operation = edit::playlist_operation(uri, None);
    assert!(operation.add.add_last());
    assert_eq!(operation.add.items.len(), 1);
    assert_eq!(operation.add.items[0].uri(), uri);
}
