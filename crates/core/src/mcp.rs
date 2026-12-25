use crate::date::Date;
use crate::store::Todo;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

const VERSIONS: [&str; 4] = ["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"];
const LONGEST: usize = 200;
pub const LARGEST: usize = 16 * 1024;

const NO_JSON: i64 = -32700;
const NO_REQUEST: i64 = -32600;
const NO_METHOD: i64 = -32601;
const NO_PARAMS: i64 = -32602;

const OFF: &str = "Access to the to-dos is switched off in Smooth under Settings, Privacy.";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    Add { text: String },
    Done { text: String, done: bool },
}

#[derive(Serialize, Deserialize)]
struct Message {
    home: String,
    change: Change,
}

pub trait List {
    fn allowed(&self) -> bool;
    fn todos(&self) -> Result<Vec<Todo>, String>;
    fn change(&self, c: &Change) -> Result<(), String>;
}

impl Change {
    fn add(text: &str) -> Result<Change, String> {
        let text = text.trim();
        if text.is_empty() {
            return Err("The text is empty.".into());
        }
        if text.chars().any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')) {
            return Err("The text must be a single line.".into());
        }
        if text.chars().count() > LONGEST {
            return Err(format!("The text is longer than {LONGEST} characters."));
        }
        Ok(Change::Add { text: text.into() })
    }
    fn done(text: &str, done: bool) -> Result<Change, String> {
        match text.trim() {
            "" => Err("The text is empty.".into()),
            t => Ok(Change::Done { text: t.into(), done }),
        }
    }
    pub fn pack(&self, home: &str) -> Vec<u8> {
        serde_json::to_vec(&Message { home: home.into(), change: self.clone() }).unwrap_or_default()
    }
    pub fn unpack(bytes: &[u8], home: &str) -> Option<Change> {
        if bytes.len() > LARGEST {
            return None;
        }
        let m: Message = serde_json::from_slice(bytes).ok()?;
        if m.home != home {
            return None;
        }
        match m.change {
            Change::Add { text } => Change::add(&text).ok(),
            Change::Done { text, done } => Change::done(&text, done).ok(),
        }
    }
    pub fn apply(&self, todos: &mut Vec<Todo>, today: Date) -> bool {
        match self {
            Change::Add { text } => todos.push(Todo::new(text.clone(), false, today)),
            Change::Done { text, done } => match todos.iter_mut().find(|t| t.text.trim() == text && t.done != *done) {
                Some(t) => t.done = *done,
                None => return false,
            },
        }
        true
    }
    pub fn seen(&self, todos: &[Todo]) -> usize {
        let (text, done) = match self {
            Change::Add { text } => (text, false),
            Change::Done { text, done } => (text, *done),
        };
        todos.iter().filter(|t| t.text.trim() == text && t.done == done).count()
    }
}

pub fn setup(exe: &str) -> String {
    json!({"mcpServers": {"smooth": {"command": exe, "args": ["--mcp"]}}}).to_string()
}

fn tools() -> Value {
    json!([
        {
            "name": "list_todos",
            "description": "Read the user's to-do list in Smooth. Returns a JSON array with the text of each entry and whether it is done. Entries that are done are left out unless include_done is true.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "include_done": { "type": "boolean", "default": false, "description": "Also return the entries that are done." }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "add_todo",
            "description": "Add an open entry to the end of the user's to-do list in Smooth. The text is kept as it is: dates and times in it do not create an event or a reminder. Entries cannot be edited or deleted later.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "text": { "type": "string", "minLength": 1, "maxLength": LONGEST, "description": "What to do, in one line." }
                },
                "required": ["text"],
                "additionalProperties": false
            }
        },
        {
            "name": "set_todo_done",
            "description": "Tick an entry of the user's to-do list in Smooth off, or open it again. If several entries have the same text, the first one that is not in the wanted state yet is changed.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "text": { "type": "string", "minLength": 1, "description": "The exact text of the entry, as list_todos returns it." },
                    "done": { "type": "boolean", "description": "true ticks the entry off, false opens it again." }
                },
                "required": ["text", "done"],
                "additionalProperties": false
            }
        }
    ])
}

type Failure = (i64, String);

fn wrong(m: impl Into<String>) -> Failure {
    (NO_PARAMS, m.into())
}

struct Args<'a>(&'a Map<String, Value>);

impl Args<'_> {
    fn only(&self, names: &[&str]) -> Result<(), Failure> {
        self.0.keys().find(|k| !names.contains(&k.as_str())).map_or(Ok(()), |k| Err(wrong(format!("Unknown argument: {k}"))))
    }
    fn text(&self, name: &str) -> Result<&str, Failure> {
        self.0.get(name).and_then(Value::as_str).ok_or_else(|| wrong(format!("{name} must be a string")))
    }
    fn flag(&self, name: &str) -> Result<bool, Failure> {
        self.0.get(name).and_then(Value::as_bool).ok_or_else(|| wrong(format!("{name} must be true or false")))
    }
}

fn call(params: &Value, list: &dyn List) -> Result<Value, Failure> {
    let name = params.get("name").and_then(Value::as_str).ok_or_else(|| wrong("name must be a string"))?;
    if !["list_todos", "add_todo", "set_todo_done"].contains(&name) {
        return Err(wrong(format!("Unknown tool: {name}")));
    }
    let none = Map::new();
    let args = Args(match params.get("arguments") {
        None => &none,
        Some(Value::Object(m)) => m,
        Some(_) => return Err(wrong("arguments must be an object")),
    });
    let done = if !list.allowed() {
        Err(OFF.into())
    } else {
        match name {
            "list_todos" => {
                args.only(&["include_done"])?;
                let all = args.0.contains_key("include_done") && args.flag("include_done")?;
                read(list, all)
            }
            "add_todo" => {
                args.only(&["text"])?;
                add(list, args.text("text")?)
            }
            _ => {
                args.only(&["text", "done"])?;
                tick(list, args.text("text")?, args.flag("done")?)
            }
        }
    };
    let failed = done.is_err();
    let text = done.unwrap_or_else(|e| e);
    Ok(json!({"content": [{"type": "text", "text": text}], "isError": failed}))
}

fn read(list: &dyn List, all: bool) -> Result<String, String> {
    let v: Vec<Value> = list.todos()?.iter().filter(|t| all || !t.done).map(|t| json!({"text": t.text, "done": t.done})).collect();
    Ok(Value::Array(v).to_string())
}
fn add(list: &dyn List, text: &str) -> Result<String, String> {
    list.change(&Change::add(text)?)?;
    Ok("Added.".into())
}
fn tick(list: &dyn List, text: &str, done: bool) -> Result<String, String> {
    let c = Change::done(text, done)?;
    let state = if done { "done" } else { "open" };
    let todos = list.todos()?;
    if !todos.iter().any(|t| t.text.trim() == text.trim()) {
        return Err("There is no to-do with this text.".into());
    }
    if !c.clone().apply(&mut todos.clone(), Date::default()) {
        return Ok(format!("It is already {state}."));
    }
    list.change(&c)?;
    Ok(format!("It is {state} now."))
}

fn respond(method: &str, params: &Value, list: &dyn List) -> Result<Value, Failure> {
    match method {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(Value::as_str);
            let version = VERSIONS.iter().find(|v| Some(**v) == asked).unwrap_or(&VERSIONS[VERSIONS.len() - 1]);
            Ok(json!({"protocolVersion": version, "capabilities": {"tools": {}}, "serverInfo": {"name": "smooth", "version": env!("CARGO_PKG_VERSION")}}))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": tools()})),
        "tools/call" => call(params, list),
        _ => Err((NO_METHOD, format!("Unknown method: {method}"))),
    }
}

pub fn answer(line: &[u8], list: &dyn List) -> Option<String> {
    if line.trim_ascii().is_empty() {
        return None;
    }
    let (id, result) = match serde_json::from_slice::<Value>(line) {
        Err(_) => (Value::Null, Err((NO_JSON, "This is not JSON".to_string()))),
        Ok(Value::Object(m)) => match (m.get("id"), m.get("method").and_then(Value::as_str)) {
            (None, Some(_)) => return None,
            (Some(id @ (Value::String(_) | Value::Number(_))), Some(method)) => (id.clone(), respond(method, m.get("params").unwrap_or(&Value::Null), list)),
            _ => (Value::Null, Err((NO_REQUEST, "This is not a request".to_string()))),
        },
        Ok(_) => (Value::Null, Err((NO_REQUEST, "This is not a request".to_string()))),
    };
    let v = match result {
        Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
        Err((code, message)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}),
    };
    Some(v.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    struct Fake {
        on: Cell<bool>,
        runs: bool,
        todos: RefCell<Vec<Todo>>,
    }
    impl List for Fake {
        fn allowed(&self) -> bool {
            self.on.get()
        }
        fn todos(&self) -> Result<Vec<Todo>, String> {
            Ok(self.todos.borrow().clone())
        }
        fn change(&self, c: &Change) -> Result<(), String> {
            if !self.runs {
                return Err("Smooth is not running.".into());
            }
            c.apply(&mut self.todos.borrow_mut(), day());
            Ok(())
        }
    }
    fn day() -> Date {
        Date::new(2026, 12, 26)
    }
    fn fake(todos: &[(&str, bool)]) -> Fake {
        Fake { on: Cell::new(true), runs: true, todos: RefCell::new(todos.iter().map(|t| Todo::new(t.0.into(), t.1, day())).collect()) }
    }
    fn ask(f: &Fake, method: &str, params: Value) -> Value {
        let line = json!({"jsonrpc": "2.0", "id": 7, "method": method, "params": params}).to_string();
        let a = answer(line.as_bytes(), f).unwrap();
        assert!(!a.contains('\n'));
        let v: Value = serde_json::from_str(&a).unwrap();
        assert_eq!((&v["jsonrpc"], &v["id"]), (&json!("2.0"), &json!(7)));
        v
    }
    fn tool(f: &Fake, name: &str, args: Value) -> (bool, String) {
        let v = ask(f, "tools/call", json!({"name": name, "arguments": args}));
        let r = &v["result"];
        (r["isError"].as_bool().unwrap(), r["content"][0]["text"].as_str().unwrap().to_string())
    }
    fn code(line: &str) -> i64 {
        let v: Value = serde_json::from_str(&answer(line.as_bytes(), &fake(&[])).unwrap()).unwrap();
        v["error"]["code"].as_i64().unwrap()
    }
    fn state(f: &Fake) -> Vec<(String, bool)> {
        f.todos.borrow().iter().map(|t| (t.text.clone(), t.done)).collect()
    }

    #[test]
    fn says_hello_in_the_version_of_the_client() {
        let f = fake(&[]);
        let version = |v: Value| ask(&f, "initialize", v)["result"]["protocolVersion"].as_str().unwrap().to_string();
        for v in VERSIONS {
            assert_eq!(version(json!({"protocolVersion": v})), v);
        }
        assert_eq!((version(json!({"protocolVersion": "1999-01-01"})), version(json!({}))), ("2025-11-25".into(), "2025-11-25".into()));
        let r = ask(&f, "initialize", json!({}));
        assert_eq!(r["result"]["serverInfo"], json!({"name": "smooth", "version": env!("CARGO_PKG_VERSION")}));
        assert_eq!(r["result"]["capabilities"], json!({"tools": {}}));
        assert_eq!(ask(&f, "ping", json!({}))["result"], json!({}));
    }
    #[test]
    fn every_tool_is_listed_and_closed() {
        let r = ask(&fake(&[]), "tools/list", json!({}));
        let t = r["result"]["tools"].as_array().unwrap();
        assert_eq!(t.iter().map(|t| t["name"].as_str().unwrap()).collect::<Vec<_>>(), ["list_todos", "add_todo", "set_todo_done"]);
        assert!(t.iter().all(|t| t["inputSchema"]["additionalProperties"] == json!(false)));
    }
    #[test]
    fn wrong_lines() {
        for quiet in ["", " \r\n", r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#, r#"{"jsonrpc":"2.0","method":"nothing"}"#] {
            assert_eq!(answer(quiet.as_bytes(), &fake(&[])), None);
        }
        assert!(answer(b"\xff\xfe", &fake(&[])).unwrap().contains("-32700"));
        assert_eq!((code("{oops"), code("[]"), code("{}")), (NO_JSON, NO_REQUEST, NO_REQUEST));
        assert_eq!(code(r#"{"id":null,"method":"ping"}"#), NO_REQUEST);
        assert_eq!(code(r#"{"id":"a","method":"resources/list"}"#), NO_METHOD);
    }
    #[test]
    fn wrong_params() {
        for p in [
            json!({}),
            json!({"name": "delete_todo"}),
            json!({"name": "list_todos", "arguments": []}),
            json!({"name": "list_todos", "arguments": {"include_done": "yes"}}),
            json!({"name": "list_todos", "arguments": {"all": true}}),
            json!({"name": "add_todo"}),
            json!({"name": "add_todo", "arguments": {"text": 5}}),
            json!({"name": "set_todo_done", "arguments": {"text": "a"}}),
        ] {
            assert_eq!(ask(&fake(&[]), "tools/call", p.clone())["error"]["code"], json!(NO_PARAMS), "{p}");
        }
    }
    #[test]
    fn reads() {
        let f = fake(&[("a", false), ("b \"c\"", true)]);
        assert_eq!(tool(&f, "list_todos", json!({})), (false, r#"[{"text":"a","done":false}]"#.into()));
        assert_eq!(tool(&f, "list_todos", json!({"include_done": true})).1, r#"[{"text":"a","done":false},{"text":"b \"c\"","done":true}]"#);
        assert_eq!(ask(&f, "tools/call", json!({"name": "list_todos"}))["result"]["isError"], json!(false));
    }
    #[test]
    fn adds() {
        let f = fake(&[]);
        assert!(!tool(&f, "add_todo", json!({"text": "  Dentist at 3 pm tomorrow "})).0);
        assert!(!tool(&f, "add_todo", json!({"text": "ż".repeat(LONGEST)})).0);
        for bad in [" ".to_string(), "a\nb".into(), "a\u{2028}b".into(), "x".repeat(LONGEST + 1)] {
            assert!(tool(&f, "add_todo", json!({"text": bad})).0);
        }
        assert_eq!((state(&f).len(), state(&f)[0].clone()), (2, ("Dentist at 3 pm tomorrow".into(), false)));
    }
    #[test]
    fn ticks_the_first_that_differs() {
        let f = fake(&[("a", true), ("a", false), ("a", false)]);
        let tick = |text: &str, done: bool| tool(&f, "set_todo_done", json!({"text": text, "done": done}));
        assert!(!tick(" a ", true).0);
        assert_eq!(state(&f).iter().map(|t| t.1).collect::<Vec<_>>(), [true, true, false]);
        assert!(!tick("a", false).0);
        assert_eq!(state(&f).iter().map(|t| t.1).collect::<Vec<_>>(), [false, true, false]);
        assert!(tick("A", true).0 && tick("", true).0);
        assert!(!tick("a", true).0 && !tick("a", true).0);
        assert_eq!(tick("a", true), (false, "It is already done.".into()));
    }
    #[test]
    fn the_switch_counts_at_once() {
        let f = fake(&[("a", false)]);
        f.on.set(false);
        for (name, args) in [("list_todos", json!({})), ("add_todo", json!({"text": "b"})), ("set_todo_done", json!({"text": "a", "done": true}))] {
            assert_eq!(tool(&f, name, args), (true, OFF.into()));
        }
        assert_eq!(state(&f), [("a".into(), false)]);
        f.on.set(true);
        assert!(!tool(&f, "list_todos", json!({})).0);
    }
    #[test]
    fn a_change_that_did_not_happen_is_an_error() {
        let f = Fake { runs: false, ..fake(&[("a", false)]) };
        assert_eq!(tool(&f, "add_todo", json!({"text": "b"})), (true, "Smooth is not running.".into()));
        assert!(tool(&f, "set_todo_done", json!({"text": "a", "done": true})).0);
    }
    #[test]
    fn messages_are_not_trusted() {
        let c = Change::Add { text: "Żółw \"x\"".into() };
        let b = c.pack(r"C:\a");
        assert_eq!((Change::unpack(&b, r"C:\a"), Change::unpack(&b, r"C:\b")), (Some(c), None));
        let tick = Change::Done { text: "x".repeat(2000), done: true };
        assert_eq!(Change::unpack(&tick.pack("h"), "h"), Some(tick));
        for bad in [&b""[..], b"\xff\xff", b"{", b"[]", b"{\"home\":\"h\"}", &b[..b.len() - 1]] {
            assert_eq!(Change::unpack(bad, "h"), None);
        }
        for text in [String::new(), "a\nb".into(), "x".repeat(LONGEST + 1), "x".repeat(LARGEST)] {
            assert_eq!(Change::unpack(&Change::Add { text }.pack("h"), "h"), None);
        }
        assert_eq!(Change::unpack(&Change::Done { text: "x".repeat(LARGEST), done: true }.pack("h"), "h"), None);
        assert_eq!(Change::unpack("[".repeat(LARGEST).as_bytes(), "h"), None);
    }
    #[test]
    fn a_change_can_be_seen() {
        let mut v = fake(&[("a", false), ("a", true)]).todos.into_inner();
        for c in [Change::Add { text: "a".into() }, Change::Done { text: "a".into(), done: true }] {
            let before = c.seen(&v);
            assert!(c.apply(&mut v, day()));
            assert_eq!(c.seen(&v), before + 1);
        }
        assert!(!Change::Done { text: "b".into(), done: true }.apply(&mut v, day()));
    }
    #[test]
    fn setup_is_json() {
        let v: Value = serde_json::from_str(&setup(r"C:\a b\smooth.exe")).unwrap();
        assert_eq!(v, json!({"mcpServers": {"smooth": {"command": r"C:\a b\smooth.exe", "args": ["--mcp"]}}}));
    }
}
