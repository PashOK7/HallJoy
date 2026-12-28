use std::io::{self, Write};
use std::slice;

pub const CLIENT_LIMIT: usize = 16;
pub const CLIENT_IDLE_MS: u32 = 5000;

// Keep a slot occupied until both its socket and worker have been reclaimed.
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_overlay_slot_v1(occupied: u32, stopping: u32) -> u32 {
    if stopping != 0 { return CLIENT_LIMIT as u32; }
    occupied.trailing_ones().min(CLIENT_LIMIT as u32)
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_overlay_idle_ms_v1() -> u32 { CLIENT_IDLE_MS }

#[test]
fn slot_limit_shutdown_and_reuse() {
    for slot in 0..CLIENT_LIMIT {
        let mask = u32::MAX ^ (1 << slot);
        assert_eq!(halljoy_overlay_slot_v1(mask, 0), slot as u32);
        assert_eq!(halljoy_overlay_slot_v1(mask, 1), CLIENT_LIMIT as u32);
    }
    assert_eq!(halljoy_overlay_slot_v1(0xffff, 0), CLIENT_LIMIT as u32);
}

const MAX_HEADERS: usize = 8 * 1024;
const MAX_TARGET: usize = 2 * 1024;
const MAX_BODY: usize = 4 * 1024;
pub const MAX_REQUEST: usize = MAX_HEADERS + MAX_BODY;
const MAX_METRIC: u64 = 1_000_000_000;

#[repr(u32)]
#[derive(Debug, PartialEq, Eq)]
pub enum ParseError {
    NeedMore = 0,
    BadRequest = 2,
    MethodNotAllowed,
    TargetTooLong,
    HeaderTooLarge,
    PayloadTooLarge,
}

#[derive(Default, Debug)]
pub struct Request<'a> {
    pub target: &'a [u8],
    pub origin: Option<&'a [u8]>,
    pub cookie: Option<&'a [u8]>,
    pub host: Option<&'a [u8]>,
    pub frame_bytes: usize,
    pub keep_alive: bool,
}

fn trim_ows(mut value: &[u8]) -> &[u8] {
    while matches!(value.first(), Some(b' ' | b'\t')) {
        value = &value[1..];
    }
    while matches!(value.last(), Some(b' ' | b'\t')) {
        value = &value[..value.len() - 1];
    }
    value
}

fn name_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&c)
}

fn decimal(bytes: &[u8]) -> Option<u64> {
    if bytes.is_empty() || !bytes.iter().all(u8::is_ascii_digit) {
        return None;
    }
    bytes.iter().try_fold(0_u64, |number, digit| {
        number.checked_mul(10)?.checked_add(u64::from(digit - b'0'))
    })
}

fn find(bytes: &[u8], delimiter: &[u8]) -> Option<usize> {
    bytes
        .windows(delimiter.len())
        .position(|part| part == delimiter)
}

pub fn parse(buffered: &[u8]) -> Result<Request<'_>, ParseError> {
    use ParseError::*;
    let Some(header_end) = find(buffered, b"\r\n\r\n") else {
        return Err(if buffered.len() > MAX_HEADERS {
            HeaderTooLarge
        } else {
            NeedMore
        });
    };
    let header_bytes = header_end + 4;
    if header_bytes > MAX_HEADERS {
        return Err(HeaderTooLarge);
    }

    let line_end = find(buffered, b"\r\n")
        .filter(|end| *end > 0)
        .ok_or(BadRequest)?;
    let mut parts = buffered[..line_end].split(|&c| c == b' ');
    let method = parts.next().ok_or(BadRequest)?;
    let target = parts.next().ok_or(BadRequest)?;
    let version = parts.next().ok_or(BadRequest)?;
    if parts.next().is_some() {
        return Err(BadRequest);
    }
    if method != b"GET" {
        return Err(MethodNotAllowed);
    }
    if !target.starts_with(b"/") {
        return Err(BadRequest);
    }
    if target.len() > MAX_TARGET {
        return Err(TargetTooLong);
    }
    if target.iter().any(|&c| c <= 0x20 || c == 0x7f) {
        return Err(BadRequest);
    }
    let http11 = version == b"HTTP/1.1";
    if !http11 && version != b"HTTP/1.0" {
        return Err(BadRequest);
    }

    let mut request = Request {
        target,
        ..Request::default()
    };
    let mut length = None;
    let mut connection_close = false;
    let mut connection_keep_alive = false;
    let mut rest = &buffered[line_end + 2..header_bytes - 2];
    let mut header_count = 0;
    while !rest.is_empty() {
        header_count += 1;
        if header_count > 64 {
            return Err(BadRequest);
        }
        let end = find(rest, b"\r\n").ok_or(BadRequest)?;
        let line = &rest[..end];
        rest = &rest[end + 2..];
        let colon = line.iter().position(|&c| c == b':').ok_or(BadRequest)?;
        let name = &line[..colon];
        let value = trim_ows(&line[colon + 1..]);
        if name.is_empty()
            || !name.iter().copied().all(name_byte)
            || value.iter().any(|&c| (c < 0x20 && c != b'\t') || c == 0x7f)
        {
            return Err(BadRequest);
        }
        if name.eq_ignore_ascii_case(b"content-length") {
            if length.is_some() {
                return Err(BadRequest);
            }
            let parsed = decimal(value).ok_or(BadRequest)?;
            if parsed > MAX_BODY as u64 {
                return Err(PayloadTooLarge);
            }
            length = Some(parsed as usize);
        } else if name.eq_ignore_ascii_case(b"transfer-encoding") {
            return Err(BadRequest);
        } else if name.eq_ignore_ascii_case(b"connection") {
            for field in value.split(|&c| c == b',').map(trim_ows) {
                connection_close |= field.eq_ignore_ascii_case(b"close");
                connection_keep_alive |= field.eq_ignore_ascii_case(b"keep-alive");
            }
        } else {
            let field = if name.eq_ignore_ascii_case(b"host") {
                &mut request.host
            } else if name.eq_ignore_ascii_case(b"origin") {
                &mut request.origin
            } else if name.eq_ignore_ascii_case(b"cookie") {
                &mut request.cookie
            } else {
                continue;
            };
            if field.replace(value).is_some() {
                return Err(BadRequest);
            }
        }
    }

    request.frame_bytes = header_bytes + length.unwrap_or_default();
    if buffered.len() < request.frame_bytes {
        return Err(NeedMore);
    }
    request.keep_alive = !connection_close && (http11 || connection_keep_alive);
    Ok(request)
}

#[repr(C)]
struct Bytes {
    offset: usize,
    length: usize,
}

impl Bytes {
    fn new(source: &[u8], value: Option<&[u8]>) -> Self {
        match value {
            Some(part) => Self {
                offset: part.as_ptr() as usize - source.as_ptr() as usize,
                length: part.len(),
            },
            None => Self {
                offset: usize::MAX,
                length: 0,
            },
        }
    }
}

#[repr(C)]
pub struct HttpRequest {
    target: Bytes,
    origin: Bytes,
    cookie: Bytes,
    host: Bytes,
    frame_bytes: usize,
    keep_alive: u32,
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_overlay_http_parse_v1(
    data: *const u8,
    size: usize,
    request: &mut HttpRequest,
) -> u32 {
    let source = unsafe { slice::from_raw_parts(data, size) };
    match parse(source) {
        Ok(parsed) => {
            *request = HttpRequest {
                target: Bytes::new(source, Some(parsed.target)),
                origin: Bytes::new(source, parsed.origin),
                cookie: Bytes::new(source, parsed.cookie),
                host: Bytes::new(source, parsed.host),
                frame_bytes: parsed.frame_bytes,
                keep_alive: u32::from(parsed.keep_alive),
            };
            1
        }
        Err(error) => error as u32,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_overlay_origin_allowed_v1(
    host: *const u8,
    host_size: usize,
    origin: *const u8,
    origin_size: usize,
    port: u16,
) -> u32 {
    let host = (!host.is_null()).then(|| unsafe { slice::from_raw_parts(host, host_size) });
    let origin = (!origin.is_null()).then(|| unsafe { slice::from_raw_parts(origin, origin_size) });
    u32::from(origin_allowed(host, origin, port))
}

pub fn origin_allowed(host: Option<&[u8]>, origin: Option<&[u8]>, port: u16) -> bool {
    let mut address = [0; 24];
    let mut writer = io::Cursor::new(address.as_mut_slice());
    if write!(writer, "127.0.0.1:{port}").is_err() {
        return false;
    }
    let end = writer.position() as usize;
    let loopback = &address[..end];
    let expected_port = &loopback[b"127.0.0.1".len()..];
    if host.is_some_and(|host| {
        !host.eq_ignore_ascii_case(loopback)
            && !host
                .split_at_checked(b"localhost".len())
                .is_some_and(|(name, suffix)| {
                    name.eq_ignore_ascii_case(b"localhost") && suffix == expected_port
                })
    }) {
        return false;
    }
    origin.is_none_or(|value| value.strip_prefix(b"http://") == Some(loopback))
}

pub fn session_cookie(cookie: &[u8], secret: &[u8]) -> bool {
    if secret.is_empty() {
        return false;
    }
    let mut values = cookie
        .split(|&c| c == b';')
        .filter_map(|field| trim_ows(field).strip_prefix(b"HallJoySession="));
    let Some(value) = values.next() else {
        return false;
    };
    if values.next().is_some() || value.len() != secret.len() {
        return false;
    }
    value
        .iter()
        .zip(secret)
        .fold(0, |diff, (a, b)| diff | (a ^ b))
        == 0
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_overlay_session_cookie_v1(
    cookie: *const u8,
    size: usize,
    secret: *const u8,
    secret_size: usize,
) -> u32 {
    u32::from(session_cookie(
        unsafe { slice::from_raw_parts(cookie, size) },
        unsafe { slice::from_raw_parts(secret, secret_size) },
    ))
}

const METRICS: [&[u8]; 10] = [
    b"frames",
    b"fetches",
    b"fetch_us",
    b"render_us",
    b"layout_us",
    b"sprite_hits",
    b"sprite_misses",
    b"label_misses",
    b"sprite_build_us",
    b"label_build_us",
];

pub fn metrics(query: &[u8]) -> Option<[u64; METRICS.len()]> {
    let values = client_metrics(query)?;
    Some(std::array::from_fn(|i| values[i]))
}

// Keep the C ABI at ten counters. The browser may send extra bounded
// timings without changing the layout of the reference application's buffer.
const EXTRA: [&[u8]; 20] = [
    b"render_peak_us", b"paint_samples", b"paint_wait_us", b"paint_peak_us",
    b"late_paints", b"errors", b"taps", b"draws", b"full", b"late_renders",
    b"first_wait_us", b"first_peak_us", b"coalesced",
    b"delta_packets", b"state_packets", b"stream_errors", b"stream_timeouts",
    b"frame_gap_us", b"long_gaps", b"batch_peak",
];
pub const CLIENT_METRICS: usize = METRICS.len() + EXTRA.len();

pub fn client_metrics(query: &[u8]) -> Option<[u64; CLIENT_METRICS]> {
    let mut values = [None; CLIENT_METRICS];
    for field in query.split(|&c| c == b'&') {
        let Some(eq) = field.iter().position(|&c| c == b'=') else {
            continue;
        };
        let Some(index) = METRICS.iter().chain(EXTRA.iter()).position(|name| *name == &field[..eq]) else {
            continue;
        };
        if values[index].is_some() {
            return None;
        }
        values[index] = Some(decimal(&field[eq + 1..]).filter(|n| *n <= MAX_METRIC)?);
    }
    let result = values.map(Option::unwrap_or_default);
    (result[0] != 0).then_some(result)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_overlay_client_metrics_v1(
    data: *const u8,
    size: usize,
    output: &mut [u64; METRICS.len()],
) -> u32 {
    let Some(parsed) = metrics(unsafe { slice::from_raw_parts(data, size) }) else {
        return 0;
    };
    *output = parsed;
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_a_pipeline_by_body_length_and_preserves_header_presence() {
        let first = b"GET /state HTTP/1.0\r\nHost:\t\r\nConnection: keep-alive\r\nContent-Length: 3\r\n\r\nabc";
        assert_eq!(
            parse(&first[..first.len() - 1]).unwrap_err(),
            ParseError::NeedMore
        );
        let mut both = first.to_vec();
        both.extend(b"GET / HTTP/1.1\r\n\r\n");
        let request = parse(&both).unwrap();
        assert_eq!(request.frame_bytes, first.len());
        assert_eq!(request.host, Some(&b""[..]));
        assert!(request.keep_alive);
        assert!(parse(&both[first.len()..]).unwrap().host.is_none());
    }

    #[test]
    fn cookie_and_metrics_keep_exact_names_and_reject_duplicates() {
        assert!(session_cookie(b"other=x; HallJoySession=1234", b"1234"));
        assert!(!session_cookie(
            b"HallJoySession=1234; HallJoySession=abcd",
            b"1234"
        ));
        assert!(!session_cookie(b"HallJoySession=1235", b"1234"));
        assert_eq!(
            metrics(b"frames=2&render_us=100&unknown=%20").unwrap()[3],
            100
        );
        assert!(metrics(b"frames=1&frames=1").is_none());
        assert_eq!(client_metrics(b"frames=3&paint_samples=2").unwrap()[11], 2);
        assert_eq!(&client_metrics(b"frames=1&first_wait_us=42&first_peak_us=24&coalesced=2").unwrap()[20..23], &[42, 24, 2]);
        assert_eq!(&client_metrics(b"frames=1").unwrap()[20..], &[0; CLIENT_METRICS - 20]);
        let extended = b"frames=1&delta_packets=42&state_packets=3&stream_errors=2&stream_timeouts=1&frame_gap_us=50000&long_gaps=5&batch_peak=12";
        assert_eq!(&client_metrics(extended).unwrap()[23..], &[42, 3, 2, 1, 50000, 5, 12]);
        assert_eq!(metrics(extended), metrics(b"frames=1"));
        assert!(client_metrics(b"frames=1&batch_peak=2&batch_peak=3").is_none());
        assert!(client_metrics(b"frames=1&errors=2&errors=3").is_none());
        assert!(client_metrics(b"frames=1&draws=1000000001").is_none());
        assert!(metrics(b"frames=1&render_us=1000000001").is_none());
    }
}
