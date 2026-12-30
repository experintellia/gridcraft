# Fork patches (experintellia/gridcraft, branch `webxdc`)

Every change this fork carries on top of upstream `storytold/gridcraft`, and the automated test that
guards it. The tests are listed one per line in [`packaging/webxdc/fork-tests.txt`](../packaging/webxdc/fork-tests.txt);
run them after every upstream merge. Where no unit test fits, the row says why and what to check by hand.

Status: 2026-12-08 (inventory of the 53 fork commits on `webxdc` since upstream `8ae67c5`; carried through the
merges of upstream `main` for #26 on 2026-12-08 and 2026-12-23). ui-egui tests live in the `it` binary since upstream merged its test files, so
`fork-tests.txt` names them with their module (`touch_typing::…`).

| Commit(s) | Fix | Regression test(s) | Notes |
|---|---|---|---|
| f76681bc | Shared workbook editing in a chat (Yjs over webxdc updates) | `collab::tests::concurrent_edits_converge`, `a_reorder_behind_snapshots_rolls_back_and_replays`, `garbage_updates_are_ignored`, `paste_ships_the_workbook_it_left`; `the_webxdc_page_loads_the_messengers_api` | Transport (`sendUpdate`, realtime channel) is wasm-only: manual, two members in one chat |
| 4af968c9 | Hostile shared ops are refused | `collab::tests::hostile_patches_are_refused`, `hostile_ops_are_skipped` | |
| 4049db41, 61df691c, f4a20f42 | One document per chat (#3, #5); password flow | `collab::tests::a_new_chat_has_no_workbook_until_someone_starts_one`, `opening_a_file_replaces_the_shared_workbook`, `passwords_stay_here`; ui-egui `a_single_document_host_offers_no_other_workbooks`, `the_start_screen_offers_a_blank_workbook_or_a_file`, `a_single_document_host_gets_the_decrypted_file_not_the_password`, `a_password_file_picked_on_the_start_screen_asks_before_replacing_a_new_workbook` | |
| 174e9b01 | Undo takes back only your own changes (#2) | `collab::tests::undo_takes_back_only_your_own_changes`, `redo_after_undo`, `undo_is_refused_when_someone_changed_the_same_cell_since`, `undo_with_nothing_of_your_own_does_nothing`, `undo_converges_when_ops_arrive_late`, `undoing_an_open_puts_the_workbook_back` | |
| 2a97c337, ad26ef13, c04c0fd4 | Shared workbook titled after the opened file; rename on File › Info; undo takes back renames | `collab::tests::opening_a_file_replaces_the_shared_workbook`, `a_rename_reaches_everyone`; engine `tests::rename_titles_an_unsaved_workbook`; web `host_save::tests::a_saved_name_replaces_a_rename_and_leaves_the_workbook_clean` (added with the #26 merge, where upstream moved host saving into `host_save.rs`) | |
| 0fdcc9e4 | The chat names the instance after the opened file | none | Manual only: `sendUpdate`'s `document` field is set in wasm-only `webxdc.rs` |
| 1eda0231, d60e9bce | Collaborators' selections shown live | ui-egui `a_collaborators_active_cell_is_tagged_with_their_name`, `a_collaborator_on_another_sheet_or_document_is_not_drawn`, `hostile_peers_never_panic` (added 2026-12-08) | Presence messages over the realtime channel: manual |
| 61e3471d, 3fde9328, 84c7fc2a | Zoom is each member's own, restored by sheet name; an opened file's zoom stands | `collab::tests::zoom_is_each_members_own`, `a_zoom_follows_its_sheet_when_someone_inserts_one_before_it` (added 2026-12-08) | |
| ef6aa0ef | base64 decoded with a lookup table | engine `io::tests::base64_round_trips_every_byte_and_refuses_other_characters` | |
| ea289bed, 8cc33077 | Save and Print dropped, layout fits a phone | ui-egui `a_single_document_host_offers_no_other_workbooks`, `the_ribbon_tabs_swipe_sideways`, `the_command_palette_fits` | |
| 2e6b03f9 | AutoSave toggle hidden on the web | none | Manual only: behind `cfg!(target_arch = "wasm32")`, which native tests can't reach |
| b3cfaa84, 426ce2ec, 0990d6c6 | Formula bar on phones: field keeps its width, fx before the Name Box (#15) | ui-egui `the_formula_field_keeps_its_width`, `fx_goes_before_the_name_box`, `a_hidden_name_box_forgets_what_was_typed`, `a_formula_bar_with_no_room_does_not_panic` | |
| 27ef3e49, e930e708, 58a6debb, fce38304, 2420e702, 51acc79e, aaca206f, a44a16c9, 9ab7c63e, 4b5a9eb2, 50bb72eb, c72ce521, 7cee86b8, 4fd444c5, ede79870 | Typing and gestures on touch screens (#14, #16, #26) | the 27 tests in `crates/ui-egui/tests/it/touch_typing.rs` | The JS glue in `web.rs` (text input over the cell, iOS focus) is manual: iOS Safari and Android Chrome |
| 3b6ead09 | iOS keyboard pan undone after an edit | none | Manual only: iOS `visualViewport` |
| 5cf5676d, d1d489ec | No double-tap zoom (`touch-action: manipulation`) | `pages_turn_off_double_tap_zoom_and_resize_for_the_keyboard` | Packaging check |
| 14c6440f, 529ca4bf | WebGL2 through glow; size-profile wasm | `the_web_build_renders_with_glow`, `web_builds_use_the_size_profile` | Packaging check |
| 11c3b132 | wasm shipped gzipped and stored in the .xdc | `the_xdc_stores_gzipped_wasm_and_names_the_fork` | Packaging check |
| 611bc8bb | Startup timing report in the console | none | Manual only: browser console |
| 91cc99d4, a1cc0e47, 824652da | Fork CI: release and preview `gridcraft.xdc`, no native releases, no SonarCloud | `fork_ci_releases_the_xdc_not_native_bundles` | Packaging check |
| 422b3057, bcabebc7, 0e7c66d1, b820b13f | Fork docs: PRs and issues go to the fork, never ask for upstream access | `fork_docs_keep_agents_on_the_fork` | |
| ArtCraft branding PR | Logo, `docs/brand/`, Discord and getartcraft.com links removed; About and README say it is an unofficial port | `the_artcraft_branding_stays_out`, ui-egui `about_says_this_is_an_unofficial_port` | `packaging/webxdc/check-branding.sh` checks every built .xdc. In a merge conflict keep the fork's README intro, NOTICE and About lines, and delete `docs/brand/` again |
| 2260f795, 1141bfbf | Release changelogs | none | Docs only |

## What changed in the #26 merge (upstream `main`, 2026-12-08)

- **Double-click timing:** the fork read egui's clock for a cell's double-click because `now_ms` read nothing
  on the web. Upstream's `now_ms` now reads the browser clock, so the fork's change was dropped.
- **IME on touch screens:** upstream publishes an IME request on every frame the grid has focus (desktop input
  methods). On a touch screen that request raises the on-screen keyboard, so there only a tap on the active
  cell asks for it, as before. A composing keyboard's preedit opens the editor only on a touch screen; on the
  desktop upstream's rule stands (the commit opens it). Guarded by `touch_typing::a_composing_keyboard_types_into_the_next_cell`
  and upstream's `ime_composition::ime_preedit_does_not_seed_editor`.
- **Undo history in shared workbooks:** upstream caps undo by memory as well as by steps. The shared
  workbook's history is still capped by steps only (`retained_bytes: 0` in `collab.rs`).
- **Test changes:** the dialog-field tests start with no field focused (upstream's dialogs now focus their
  first field on opening); the phone-width test applies the interface scale through `before_input`, as
  upstream's tests do; the desktop-touchscreen test allows upstream's grid IME request but not the kept keyboard.
- **Upstream release notifications:** upstream added `notify-services.yml`, which tells ArtCraft's services about
  a release. The fork runs it only on `storytold/gridcraft`, so a fork .xdc release notifies nobody upstream
  (`fork_ci_releases_the_xdc_not_native_bundles`).
- **Taps on the text input (2026-12-24):** egui 0.37's text agent has `pointer-events: none`, so a tap on the
  active cell reached the canvas, not the input over it, and didn't edit. Found by the emulated-phone test of the
  .xdc. The shell's `cover()` turns the pointer back on over a zone (`the_text_input_over_a_zone_takes_the_tap`).
- **Web renderer:** upstream's web shell moved to wgpu; the fork keeps glow (WebGL2) for size and reach.
