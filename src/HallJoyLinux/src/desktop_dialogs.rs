//! FileChooser from the user's desktop. No shell, external helper or
//! application-specific file browser. One private connection per request.
use futures_lite::{StreamExt, future};
use std::{
    collections::HashMap, ffi::OsString, io, os::unix::{ffi::OsStringExt, fs::PermissionsExt},
    num::NonZero, path::{Path, PathBuf},
};
use zbus::{
    Connection, MatchRule, MessageStream, Proxy, message::Type,
    OwnedObjectPath, OwnedVariant, Variant,
};

const DESKTOP: &str = "org.freedesktop.portal.Desktop";
const OBJECT: &str = "/org/freedesktop/portal/desktop";
const API: &str = "org.freedesktop.portal.FileChooser";

pub(crate) fn native_program(path: &Path) -> bool {
    path.is_absolute() && path.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

fn local_path(uri: &str) -> Option<PathBuf> {
    let path = uri.strip_prefix("file://")?;
    if !path.starts_with('/') || path.starts_with("//") || path.len() > 12288 || path.contains(['?', '#']) {
        return None;
    }
    let mut it = path.bytes();
    let mut out = Vec::with_capacity(path.len());
    while let Some(c) = it.next() {
        let c = if c == b'%' {
            let hi = char::from(it.next()?).to_digit(16)?;
            let lo = char::from(it.next()?).to_digit(16)?;
            let byte = (hi * 16 + lo) as u8;
            if byte == b'/' { return None; }
            byte
        } else { c };
        if c == 0 { return None; }
        out.push(c);
    }
    let file = PathBuf::from(OsString::from_vec(out));
    file.file_name()?;
    Some(file)
}

fn selection(code: u32, mut fields: HashMap<String, OwnedVariant>) -> io::Result<Option<PathBuf>> {
    if code == 1 { return Ok(None); }
    if code != 0 { return Err(io::ErrorKind::Other.into()); }
    let paths = fields.remove("uris").and_then(|v| Vec::<String>::try_from(v).ok())
        .ok_or(io::ErrorKind::InvalidData)?;
    let [one] = paths.as_slice() else { return Err(io::ErrorKind::InvalidData.into()); };
    local_path(one).map(Some).ok_or_else(|| io::ErrorKind::InvalidData.into())
}

pub(crate) fn choose(owner: isize, title: &str, filters: &[(&str, &str)], export: Option<(&str, &str)>)
    -> io::Result<Option<PathBuf>>
{
    // Unsupported is the explicit request for manual path entry. Never
    // silently retry a cancelled or malformed portal response.
    future::block_on(request(owner, title, filters, export))
        .map_err(|_| io::ErrorKind::Unsupported)?
}

async fn request(owner: isize, title: &str, filters: &[(&str, &str)], export: Option<(&str, &str)>)
    -> zbus::Result<io::Result<Option<PathBuf>>>
{
    let conn = Connection::session().await?;
    let portal = Proxy::new(&conn, DESKTOP, OBJECT, API).await?;
    let mut owners = portal.receive_owner_changed().await?;
    let rule = MatchRule::builder().msg_type(Type::Signal)
        .sender(DESKTOP).interface("org.freedesktop.portal.Request").member("Response").build()?;
    let mut stream = MessageStream::for_match_rule(rule, &conn, NonZero::new(4)).await?;
    let parent = if owner > 0 { format!("x11:{owner:x}") } else { String::new() };
    let mut options = HashMap::from([
        ("handle_token", Variant::from("halljoy_picker")),
        ("modal", Variant::from(true)),
    ]);
    if let Some((name, ext)) = export {
        options.insert("current_name", Variant::from(format!("{name}.{ext}")));
    }
    // A native Linux executable does not have a required extension. Do
    // not hide it, a Wine .exe or an old profile in a case-sensitive glob.
    if !filters.iter().any(|(_, mask)| *mask == "*.exe") {
        let items: Vec<_> = filters.iter().map(|&(label, mask)| {
            let glob = match mask {
                "*.*" => "*",
                "*.hjprofile" => "*.[hH][jJ][pP][rR][oO][fF][iI][lL][eE]",
                "*.log" => "*.[lL][oO][gG]",
                other => other,
            };
            (label, vec![(0u32, glob)])
        }).collect();
        options.insert("filters", Variant::from(items));
    }
    let method = if export.is_some() { "SaveFile" } else { "OpenFile" };
    let reply = portal.call_method(method, &(parent, title, options)).await?;
    let Some(sender) = reply.header().sender().map(|s| s.as_str().to_owned()) else {
        return Ok(Err(io::ErrorKind::InvalidData.into()));
    };
    let token: OwnedObjectPath = reply.body().deserialize()?;
    Ok(future::or(async {
        while let Some(Ok(msg)) = stream.next().await {
            if msg.header().path() != Some(&*token) || msg.header().sender().map(|s| s.as_str()) != Some(&sender) { continue; }
            return match msg.body().deserialize() {
                Ok((status, fields)) => selection(status, fields),
                Err(_) => Err(io::ErrorKind::InvalidData.into()),
            };
        }
        Err(io::ErrorKind::BrokenPipe.into())
    }, async {
        while let Some(peer) = owners.next().await {
            if peer.as_ref().is_none_or(|p| p.as_str() != sender) { break; }
        }
        Err(io::ErrorKind::BrokenPipe.into())
    }).await)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_single_local_selection_can_reach_profile_io() {
        let list = |paths: Vec<&str>| HashMap::from([("uris".to_owned(), OwnedVariant::try_from(Variant::from(paths)).unwrap())]);
        let path = "file:///games/%D0%9C%D0%B8%D1%80%20%231%2B+%25/Game.EXE";
        assert_eq!(selection(0, list(vec![path])).unwrap(), Some(PathBuf::from("/games/Мир #1++%/Game.EXE")));
        assert!(selection(0, list(vec![path, path])).is_err());
        assert!(selection(0, HashMap::new()).is_err());
        assert!(selection(1, list(vec![path])).unwrap().is_none());
        assert!(selection(2, list(vec![path])).is_err());
        for uri in ["http://host/example", "file://host/a", "file:////host/a", "file:///a?b", "file:///a#b",
                    "file:///a%00", "file:///a%2fother", "file:///a%", "file:///a%0g", "file:///"] {
            assert!(local_path(uri).is_none(), "{uri}");
        }
        assert!(!native_program(Path::new("/")));
        assert!(native_program(&std::env::current_exe().unwrap()));
    }

    struct Picker;
    type Options = HashMap<String, OwnedVariant>;

    async fn respond(conn: &Connection, status: u32) -> OwnedObjectPath {
        let path = "/org/freedesktop/portal/desktop/request/hj/fixture";
        // Responses are allowed to race ahead of the method reply. An
        // unrelated request on the same connection must not win.
        for (request, uri) in [("/unrelated", "file:///wrong"), (path, "file:///games/Game%20A")] {
            let fields = HashMap::from([("uris", Variant::from(vec![uri]))]);
            conn.emit_signal(None::<&str>, request, "org.freedesktop.portal.Request",
                "Response", &(status, fields)).await.unwrap();
        }
        OwnedObjectPath::try_from(path).unwrap()
    }

    #[zbus::interface(name = "org.freedesktop.portal.FileChooser")]
    impl Picker {
        async fn open_file(&self, parent: String, title: String, options: Options,
                           #[zbus(connection)] conn: &Connection) -> OwnedObjectPath {
            assert_eq!(parent, "x11:ab");
            assert_eq!(title, "game");
            assert!(options.contains_key("modal") && !options.contains_key("filters"));
            respond(conn, 0).await
        }
        async fn save_file(&self, parent: String, title: String, mut options: Options,
                           #[zbus(connection)] conn: &Connection) -> OwnedObjectPath {
            assert!(parent.is_empty());
            let name = match title.as_str() {
                "save" => "Ace.hjprofile",
                "log" => "HallJoy.log",
                _ => panic!("unexpected SaveFile call"),
            };
            assert_eq!(String::try_from(options.remove("current_name").unwrap()).unwrap(), name);
            assert!(options.contains_key("filters"));
            respond(conn, 1).await
        }
    }

    #[test]
    #[ignore = "requires tools/run_linux_bus_tests.sh or the isolated QEMU bus"]
    fn private_bus_file_picker() {
        crate::desktop::shell::assert_private_bus();
        let host = future::block_on(zbus::connection::Builder::session()
            .serve_at(OBJECT, Picker).name(DESKTOP).build()).unwrap();
        assert_eq!(choose(0xab, "game", &[("program", "*.exe")], None).unwrap(),
                   Some(PathBuf::from("/games/Game A")));
        assert!(choose(0, "save", &[("profile", "*.hjprofile")], Some(("Ace", "hjprofile"))).unwrap().is_none());
        assert!(choose(0, "log", &[("log", "*.log")], Some(("HallJoy", "log"))).unwrap().is_none());
        future::block_on(host.release_name(DESKTOP)).unwrap();
        assert_eq!(choose(0, "game", &[], None).unwrap_err().kind(), io::ErrorKind::Unsupported);
    }
}
