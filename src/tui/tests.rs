use std::fs::{self, OpenOptions};
use std::path::PathBuf;

use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::{Value, json};

use super::app::{Action, App};
use super::data::now_ms;
use crate::home::Home;
use crate::{identity, log};

const SERVER: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const STRANGER: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

struct Fixture {
    home: Home,
    own_id: String,
    root: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Fixture {
        let root = std::env::temp_dir().join(format!("heads-up-tui-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let home = Home::open(&root).unwrap();
        let own_id = identity::load_or_create(&home.identity()).id;
        let config = json!({
            "name": "laptop",
            "shared_topics": ["setup", "notes"],
            "agents": {"claude": {"allowed_paths": ["/srv/docs"], "allowed_commands": [["git", "status"]]}},
            "rules": {"default": "laptop"}
        });
        fs::write(home.config(), config.to_string()).unwrap();
        fs::write(home.approved(), format!("{SERVER} server\n")).unwrap();
        let status = json!({
            "node": {"pid": 4242, "listening": "0.0.0.0:7000", "since_ms": now_ms()},
            "devices": {
                SERVER: {"addr": "192.0.2.7:7000", "state": "connected", "since_ms": now_ms() - 5000, "detail": null},
                STRANGER: {"addr": "192.0.2.9:7000", "state": "discovered"}
            }
        });
        fs::write(home.status(), status.to_string()).unwrap();
        let fixture = Fixture { home, own_id, root };
        fixture.write_log(&fixture.home.own_log(), &fixture.own_id, &[
            (1, "2026-12-18T09:00:00Z", "setup", "db-host", "port 5432", vec![]),
            (2, "2026-12-18T09:30:00Z", "notes", "wifi", "old wifi", vec![]),
            (3, "2026-12-18T11:00:00Z", "notes", "wifi", "new wifi\nsecond line", vec![(&fixture.own_id, 2)]),
            (4, "2026-12-18T08:00:00Z", "private", "zeta", "mine", vec![]),
        ]);
        fixture.write_log(&fixture.home.copy_of(SERVER), SERVER, &[
            (1, "2026-12-18T10:00:00Z", "setup", "db-host", "port 6543", vec![]),
            (2, "2026-12-18T08:30:00Z", "private", "zeta", "theirs", vec![]),
        ]);
        fixture
    }

    fn write_log(&self, path: &std::path::Path, from: &str, entries: &[(u64, &str, &str, &str, &str, Vec<(&String, u64)>)]) {
        for (seq, stated_at, topic, key, text, replaces) in entries {
            let replaces: Vec<Value> = replaces.iter().map(|(from, seq)| json!({"from": from, "seq": seq})).collect();
            let item = json!({"stated_at": stated_at, "by": format!("claude on {}", if from == SERVER { "server" } else { "laptop" }), "topic": topic, "kind": "fact", "key": key, "replaces": replaces, "text": text});
            log::append_line(path, &json!({"from": from, "seq": seq, "item": item}).to_string()).unwrap();
        }
    }

    fn app(&self) -> App {
        App::new(&self.home).unwrap()
    }

    fn config(&self) -> Value {
        serde_json::from_str(&fs::read_to_string(self.home.config()).unwrap()).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn hold_node_lock(fixture: &Fixture) -> std::fs::File {
    let lock = OpenOptions::new().create(true).truncate(false).write(true).open(fixture.home.node_lock()).unwrap();
    lock.lock().unwrap();
    lock
}

fn press(app: &mut App, code: KeyCode) -> Action {
    app.handle(KeyEvent::new(code, KeyModifiers::NONE))
}

fn press_all(app: &mut App, keys: &str) {
    for letter in keys.chars() {
        press(app, KeyCode::Char(letter));
    }
}

fn screen_text(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(120, 22)).unwrap();
    terminal.draw(|frame| app.draw(frame)).unwrap();
    let buffer = terminal.backend().buffer();
    let width = buffer.area.width as usize;
    let symbols: Vec<&str> = buffer.content().iter().map(|cell| cell.symbol()).collect();
    symbols.chunks(width).map(|row| row.concat().trim_end().to_string()).collect::<Vec<_>>().join("\n")
}

fn own_entries(fixture: &Fixture) -> Vec<crate::item::Entry> {
    log::entries(&fixture.home.own_log())
}

#[test]
fn machines_screen_lists_paired_and_unpaired_devices() {
    let fixture = Fixture::new("machines");
    let _node = hold_node_lock(&fixture);
    let screen = screen_text(&fixture.app());
    assert!(screen.contains("server") && screen.contains("bbbbbbbb") && screen.contains("connected"), "{screen}");
    assert!(screen.contains("192.0.2.7:7000") && screen.contains("5s ago"), "{screen}");
    assert!(screen.contains(STRANGER) && screen.contains("discovered"), "{screen}");
    assert!(screen.contains("node running (pid 4242, listening on 0.0.0.0:7000)"), "{screen}");
}

#[test]
fn machines_screen_marks_catching_up_and_blocked() {
    let fixture = Fixture::new("marks");
    fs::write(fixture.home.catching_up(SERVER), "").unwrap();
    fs::create_dir_all(fixture.home.blocked(SERVER).parent().unwrap()).unwrap();
    fs::write(fixture.home.blocked(SERVER), "two entries with one seq\n").unwrap();
    let screen = screen_text(&fixture.app());
    assert!(screen.contains("catching up") && screen.contains("BLOCKED"), "{screen}");
}

#[test]
fn a_machine_whose_copy_reached_the_limit_is_marked_full() {
    let fixture = Fixture::new("full");
    assert!(!screen_text(&fixture.app()).contains("FULL"));
    let mut config = fixture.config();
    config["max_peer_log_bytes"] = json!(fs::metadata(fixture.home.copy_of(SERVER)).unwrap().len());
    fs::write(fixture.home.config(), config.to_string()).unwrap();
    let screen = screen_text(&fixture.app());
    assert!(screen.contains("FULL"), "{screen}");
}

#[test]
fn node_not_running_is_said_plainly_and_a_held_lock_means_running() {
    let fixture = Fixture::new("lock");
    let lock = hold_node_lock(&fixture);
    assert!(screen_text(&fixture.app()).contains("node running"));
    lock.unlock().unwrap();
    let screen = screen_text(&fixture.app());
    assert!(screen.contains("node not running"), "{screen}");
    assert!(!screen.contains("node running"), "{screen}");
}

#[test]
fn approving_an_unpaired_device_asks_for_a_comparison_and_writes_approved() {
    let fixture = Fixture::new("approve");
    let mut app = fixture.app();
    press_all(&mut app, "a");
    assert!(app.dialog.is_none(), "a on a paired machine opens nothing");
    press_all(&mut app, "ja");
    let dialog = screen_text(&app);
    assert!(dialog.contains(STRANGER) && dialog.contains("heads-up id"), "{dialog}");
    press_all(&mut app, "builder");
    press(&mut app, KeyCode::Enter);
    let approved = fs::read_to_string(fixture.home.approved()).unwrap();
    assert!(approved.contains(&format!("{STRANGER} builder")), "{approved}");
    let screen = screen_text(&app);
    assert!(screen.contains("approved builder"), "{screen}");
    assert!(!screen.contains(STRANGER), "{screen}");
}

#[test]
fn x_on_a_paired_machine_asks_first_and_then_revokes_it() {
    let fixture = Fixture::new("revoke");
    let mut app = fixture.app();
    press_all(&mut app, "jx");
    assert!(app.dialog.is_none(), "x on an unpaired device opens nothing");
    press_all(&mut app, "kx");
    let dialog = screen_text(&app);
    assert!(dialog.contains("Revoke server?") && dialog.contains(SERVER) && dialog.contains("Values it replaced become current again"), "{dialog}");
    press_all(&mut app, "n");
    assert!(fs::read_to_string(fixture.home.approved()).unwrap().contains(SERVER));
    assert!(fixture.home.copy_of(SERVER).exists());

    press_all(&mut app, "xy");
    assert!(!fs::read_to_string(fixture.home.approved()).unwrap().contains(SERVER));
    assert!(!fixture.home.copy_of(SERVER).exists());
    let screen = screen_text(&app);
    assert!(screen.contains("revoked server") && screen.contains("No paired machines"), "{screen}");
    assert!(screen.contains(SERVER), "the revoked machine is listed with the unpaired devices: {screen}");
    press_all(&mut app, "2");
    assert!(!screen_text(&app).contains("port 6543"));
}

#[test]
fn the_sharing_screen_counts_the_items_waiting_for_each_agent() {
    let fixture = Fixture::new("waiting");
    let mut app = fixture.app();
    press_all(&mut app, "4");
    let screen = screen_text(&app);
    assert!(screen.contains("claude: 2 waiting"), "{screen}");
}

#[test]
fn a_name_with_a_space_is_refused_and_nothing_is_written() {
    let fixture = Fixture::new("badname");
    let mut app = fixture.app();
    press_all(&mut app, "ja");
    press_all(&mut app, "my desk");
    press(&mut app, KeyCode::Enter);
    assert!(!fs::read_to_string(fixture.home.approved()).unwrap().contains(STRANGER));
    assert!(screen_text(&app).contains("error: a machine name is one word"));
    press(&mut app, KeyCode::Esc);
    assert!(app.dialog.is_none());
}

#[test]
fn items_are_listed_newest_first_with_replaced_ones_marked_and_open_in_full() {
    let fixture = Fixture::new("items");
    let mut app = fixture.app();
    press_all(&mut app, "2");
    let screen = screen_text(&app);
    let new_wifi = screen.find("new wifi").unwrap();
    let server_item = screen.find("port 6543").unwrap();
    let old_wifi = screen.find("old wifi").unwrap();
    assert!(new_wifi < server_item && server_item < old_wifi, "{screen}");
    let old_line = screen.lines().find(|line| line.contains("old wifi")).unwrap();
    assert!(old_line.contains("[replaced]"), "{old_line}");
    assert!(!screen.lines().find(|line| line.contains("new wifi")).unwrap().contains("[replaced]"));
    press(&mut app, KeyCode::Enter);
    let opened = screen_text(&app);
    assert!(opened.contains("Topic:     notes") && opened.contains("second line") && opened.contains("Replaces:"), "{opened}");
    press(&mut app, KeyCode::Esc);
    assert!(screen_text(&app).contains("Items, newest first"));
}

#[test]
fn an_open_item_stays_open_when_newer_items_arrive() {
    let fixture = Fixture::new("follow");
    let mut app = fixture.app();
    press_all(&mut app, "2j");
    press(&mut app, KeyCode::Enter);
    assert!(screen_text(&app).contains("port 6543"));
    fixture.write_log(&fixture.home.copy_of(SERVER), SERVER, &[(3, "2026-12-18T23:00:00Z", "setup", "cache", "newest", vec![])]);
    app.reload();
    let screen = screen_text(&app);
    assert!(screen.contains("port 6543") && !screen.contains("newest"), "{screen}");
}

#[test]
fn a_conflict_view_closes_when_its_conflict_is_settled_elsewhere() {
    let fixture = Fixture::new("settled");
    let mut app = fixture.app();
    press_all(&mut app, "3");
    press(&mut app, KeyCode::Enter);
    assert!(screen_text(&app).contains("Sides of db-host"));
    let both = vec![(&fixture.own_id, 1), (&fixture.own_id, 2)];
    let server = SERVER.to_string();
    let replaces = vec![both[0], (&server, 1)];
    fixture.write_log(&fixture.home.own_log(), &fixture.own_id, &[(5, "2026-12-18T12:00:00Z", "setup", "db-host", "port 1", replaces)]);
    app.reload();
    let screen = screen_text(&app);
    assert!(screen.contains("Keys in conflict") && screen.contains("zeta") && !screen.contains("Sides of"), "{screen}");
}

#[test]
fn a_long_item_scrolls_to_its_last_line() {
    let fixture = Fixture::new("long");
    let text: String = (1..=60).map(|number| format!("line-{number}\n")).collect();
    fixture.write_log(&fixture.home.own_log(), &fixture.own_id, &[(5, "2026-12-18T23:00:00Z", "setup", "long", &text, vec![])]);
    let mut app = fixture.app();
    press_all(&mut app, "2");
    press(&mut app, KeyCode::Enter);
    assert!(!screen_text(&app).contains("line-60"));
    for _ in 0..80 {
        press(&mut app, KeyCode::Down);
    }
    let bottom = screen_text(&app);
    assert!(bottom.contains("line-60"), "{bottom}");
    press(&mut app, KeyCode::PageUp);
    let up = screen_text(&app);
    assert!(up.contains("line-50") && !up.contains("line-60"), "one page up moves at once: {up}");
}

#[test]
fn control_characters_from_a_peer_never_reach_the_terminal() {
    let fixture = Fixture::new("escape");
    fixture.write_log(&fixture.home.copy_of(SERVER), SERVER, &[(3, "2026-12-18T23:00:00Z", "setup", "esc\u{1b}[2J", "a\u{1b}]52;c;aGk=\u{7}\tb", vec![])]);
    let mut app = fixture.app();
    press_all(&mut app, "2");
    for key in [KeyCode::Null, KeyCode::Enter] {
        press(&mut app, key);
        let screen = screen_text(&app);
        assert!(screen.contains("52;c;aGk="), "{screen}");
        assert!(!screen.chars().any(|c| c.is_control() && c != '\n'), "{screen:?}");
    }
}

#[test]
fn picking_a_side_publishes_a_decision_with_that_sides_text() {
    let fixture = Fixture::new("pick");
    let mut app = fixture.app();
    press_all(&mut app, "3");
    assert!(screen_text(&app).contains("db-host"));
    press(&mut app, KeyCode::Enter);
    let sides = screen_text(&app);
    assert!(sides.contains("port 5432") && sides.contains("port 6543"), "{sides}");
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let decision = own_entries(&fixture).pop().unwrap();
    assert!(decision.item.decision && decision.item.key.as_deref() == Some("db-host"));
    assert_eq!(decision.item.text.as_deref(), Some("port 6543"));
    assert_eq!(decision.item.replaces.len(), 2);
    assert!(screen_text(&app).contains(&format!("decided db-host: published item {}", decision.seq)));
    assert!(!screen_text(&app).contains("port 5432"));
}

#[test]
fn typing_a_value_publishes_it_as_the_decision() {
    let fixture = Fixture::new("type");
    let mut app = fixture.app();
    press_all(&mut app, "3t");
    press_all(&mut app, "port 7000");
    press(&mut app, KeyCode::Backspace);
    press_all(&mut app, "1");
    press(&mut app, KeyCode::Enter);
    let decision = own_entries(&fixture).pop().unwrap();
    assert!(decision.item.decision);
    assert_eq!(decision.item.text.as_deref(), Some("port 7001"));
}

#[test]
fn retracting_asks_first_and_publishes_a_decision_without_text() {
    let fixture = Fixture::new("retract");
    let mut app = fixture.app();
    let before = own_entries(&fixture).len();
    press_all(&mut app, "3r");
    assert!(screen_text(&app).contains("Retract it?"));
    press_all(&mut app, "n");
    assert_eq!(own_entries(&fixture).len(), before);
    press_all(&mut app, "ry");
    let decision = own_entries(&fixture).pop().unwrap();
    assert!(decision.item.decision && decision.item.text.is_none());
}

#[test]
fn picking_on_a_topic_this_machine_does_not_share_shows_the_error() {
    let fixture = Fixture::new("unshared");
    let mut app = fixture.app();
    let before = own_entries(&fixture).len();
    press_all(&mut app, "3j");
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Enter);
    let screen = screen_text(&app);
    assert!(screen.contains("does not share the topic \"private\""), "{screen}");
    assert_eq!(own_entries(&fixture).len(), before);
}

#[test]
fn adding_and_removing_a_topic_changes_config_and_keeps_other_fields() {
    let fixture = Fixture::new("topics");
    let mut app = fixture.app();
    press_all(&mut app, "4a");
    press_all(&mut app, "builds");
    press(&mut app, KeyCode::Enter);
    let config = fixture.config();
    assert_eq!(config["shared_topics"], json!(["setup", "notes", "builds"]));
    assert_eq!(config["agents"]["claude"]["allowed_paths"], json!(["/srv/docs"]));
    assert_eq!(config["rules"]["default"], json!("laptop"));
    assert_eq!(config["name"], json!("laptop"));
    assert!(screen_text(&app).contains("builds"));

    press_all(&mut app, "jd");
    assert!(screen_text(&app).contains("Stop sharing notes?"));
    press(&mut app, KeyCode::Enter);
    let config = fixture.config();
    assert_eq!(config["shared_topics"], json!(["setup", "builds"]));
    assert_eq!(config["rules"]["default"], json!("laptop"));
}

#[test]
fn an_edit_made_elsewhere_is_not_lost_when_a_topic_is_added() {
    let fixture = Fixture::new("fresh");
    let mut app = fixture.app();
    let mut config = fixture.config();
    config["name"] = json!("renamed");
    fs::write(fixture.home.config(), config.to_string()).unwrap();
    press_all(&mut app, "4a");
    press_all(&mut app, "x");
    press(&mut app, KeyCode::Enter);
    assert_eq!(fixture.config()["name"], json!("renamed"));
}

#[test]
fn navigation_keys_switch_screens_and_q_quits() {
    let fixture = Fixture::new("keys");
    let mut app = fixture.app();
    press(&mut app, KeyCode::Tab);
    assert!(screen_text(&app).contains("Items, newest first"));
    press(&mut app, KeyCode::BackTab);
    assert!(screen_text(&app).contains("Paired machines"));
    press_all(&mut app, "4");
    assert!(screen_text(&app).contains("Shared topics"));
    assert!(matches!(press(&mut app, KeyCode::Char('q')), Action::Quit));
}

#[test]
fn each_screen_shows_what_the_owner_needs() {
    let fixture = Fixture::new("screens");
    let mut app = fixture.app();
    let _node = hold_node_lock(&fixture);
    let mut shown = String::new();
    for number in ["1", "2", "3", "4"] {
        press_all(&mut app, number);
        shown += &format!("---- screen {number} ----\n{}\n", screen_text(&app));
        if number == "3" {
            press(&mut app, KeyCode::Enter);
            shown += &format!("---- screen 3, sides of one key ----\n{}\n", screen_text(&app));
        }
    }
    println!("{shown}");
    let sharing = screen_text(&app);
    assert!(sharing.contains("allowed paths:    /srv/docs") && sharing.contains("allowed commands: git status"), "{sharing}");
}
