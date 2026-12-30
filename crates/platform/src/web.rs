//! Fetching documents, and new versions of the program.
use std::ffi::c_void;
use windows::core::*;
use windows::Win32::Foundation::{ERROR_FILE_TOO_LARGE, E_INVALIDARG};
use windows::Win32::Networking::WinHttp::*;

struct Handle(*mut c_void);
impl Handle {
    fn new(p: *mut c_void) -> Result<Handle> {
        if p.is_null() {
            Err(Error::from_thread())
        } else {
            Ok(Handle(p))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

const LIMIT: usize = 8 << 20;

pub fn get(url: &str) -> Result<String> {
    get_up_to(url, LIMIT)
}
/// The same for what may be longer.
pub fn get_up_to(url: &str, limit: usize) -> Result<String> {
    fetch(url, limit, |_| {}).map(|b| String::from_utf8_lossy(&b).into_owned())
}
/// The server has answered that there is no such thing.
pub fn missing(e: &Error) -> bool {
    e.code() == status(404)
}
fn status(code: u32) -> HRESULT {
    HRESULT(0x8019_0000u32 as i32 | code as i32)
}

fn endpoint(url: &str) -> Result<(HSTRING, u16, HSTRING)> {
    unsafe {
        let wide: Vec<u16> = url.encode_utf16().collect();
        // A length of 0 tells WinHTTP to look for a terminating NUL, which wide does not have.
        if wide.is_empty() || wide.contains(&0) {
            return Err(E_INVALIDARG.into());
        }
        let mut u = URL_COMPONENTS { dwStructSize: size_of::<URL_COMPONENTS>() as u32, dwHostNameLength: u32::MAX, dwUrlPathLength: u32::MAX, ..Default::default() };
        WinHttpCrackUrl(&wide, 0, &mut u)?;
        // Nothing the shell fetches has a reason to travel unencrypted.
        if u.nScheme != WINHTTP_INTERNET_SCHEME_HTTPS || u.dwHostNameLength == 0 || u.lpszHostName.is_null() {
            return Err(E_INVALIDARG.into());
        }
        // CrackUrl returns a view into the input. Slice the original allocation,
        // not an unchecked pointer from an incomplete URL.
        let offset = (u.lpszHostName.0 as usize).checked_sub(wide.as_ptr() as usize).ok_or(E_INVALIDARG)?;
        let tail = wide.get(offset / size_of::<u16>()..).ok_or(E_INVALIDARG)?;
        let (host, rest) = tail.split_at_checked(u.dwHostNameLength as usize).ok_or(E_INVALIDARG)?;
        Ok((HSTRING::from_wide(host), u.nPort, HSTRING::from_wide(&request_path(rest))))
    }
}

/// What is longer than `limit` bytes is an error: a part of it could be taken for the whole. `so_far` hears how many there are.
pub fn fetch(url: &str, limit: usize, so_far: impl FnMut(usize)) -> Result<Vec<u8>> {
    let (host, port, path) = endpoint(url)?;
    unsafe {
        let agent = HSTRING::from(concat!("Smooth/", env!("CARGO_PKG_VERSION")));
        let s = Handle::new(WinHttpOpen(&agent, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
        WinHttpSetTimeouts(s.0, 5000, 5000, 5000, 10000)?;
        // No compression: with it, reading fails on some machines, and the documents are small.
        let c = Handle::new(WinHttpConnect(s.0, &host, port, 0))?;
        let r = Handle::new(WinHttpOpenRequest(c.0, w!("GET"), &path, None, None, std::ptr::null(), WINHTTP_FLAG_SECURE))?;
        receive(&r, limit, so_far)
    }
}

/// Local IPC only. Neither a user URL nor a redirect can change the host or ask
/// Magpie to contact a provider. Never send Windows credentials to a local port.
pub fn magpie_quotas(port: u16) -> Result<String> {
    magpie(port, w!("/v1/magpie/quotas?kept=1"))
}

pub(crate) fn magpie(port: u16, path: PCWSTR) -> Result<String> {
    unsafe {
        let s = Handle::new(WinHttpOpen(w!("Smooth"), WINHTTP_ACCESS_TYPE_NO_PROXY, None, None, 0))?;
        WinHttpSetTimeouts(s.0, 1000, 1000, 1000, 2000)?;
        let c = Handle::new(WinHttpConnect(s.0, w!("127.0.0.1"), port, 0))?;
        let r = Handle::new(WinHttpOpenRequest(c.0, w!("GET"), path, None, None, std::ptr::null(), WINHTTP_OPEN_REQUEST_FLAGS(0)))?;
        let disabled = WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_AUTHENTICATION | WINHTTP_DISABLE_COOKIES;
        WinHttpSetOption(Some(r.0), WINHTTP_OPTION_DISABLE_FEATURE, Some(&disabled.to_ne_bytes()))?;
        String::from_utf8(receive(&r, 1 << 20, |_| {})?).map_err(|_| E_INVALIDARG.into())
    }
}

fn receive(r: &Handle, limit: usize, mut so_far: impl FnMut(usize)) -> Result<Vec<u8>> {
    unsafe {
        WinHttpSendRequest(r.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut())?;
        let (mut code, mut n) = (0u32, 4u32);
        WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some(&mut code as *mut _ as _), &mut n, std::ptr::null_mut())?;
        if code != 200 {
            return Err(Error::new(status(code), format!("HTTP {code}")));
        }
        let mut out = vec![];
        let mut b = [0u8; 16384];
        loop {
            let mut n = 0;
            WinHttpReadData(r.0, b.as_mut_ptr() as _, b.len() as u32, &mut n)?;
            if n == 0 {
                break;
            }
            if out.len() + n as usize > limit {
                return Err(ERROR_FILE_TOO_LARGE.into());
            }
            out.extend_from_slice(&b[..n as usize]);
            so_far(out.len());
        }
        Ok(out)
    }
}

/// What follows the host in a URL, as the path of a request: `:port` is dropped, a missing path
/// becomes `/` (also before a query), and the `#fragment` is never sent.
fn request_path(rest: &[u16]) -> Vec<u16> {
    let rest = rest.strip_prefix(&[b':' as u16]).map_or(rest, |r| {
        let n = r.iter().take_while(|c| (b'0' as u16..=b'9' as u16).contains(c)).count();
        &r[n..]
    });
    let rest = &rest[..rest.iter().position(|c| *c == b'#' as u16).unwrap_or(rest.len())];
    let mut out = vec![];
    if rest.first() != Some(&(b'/' as u16)) {
        out.push(b'/' as u16);
    }
    out.extend_from_slice(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn path(s: &str) -> String {
        String::from_utf16(&request_path(&s.encode_utf16().collect::<Vec<_>>())).unwrap()
    }
    #[test]
    fn a_missing_path_is_the_root() {
        assert_eq!(path(""), "/");
        assert_eq!(path("?ics=1"), "/?ics=1");
        assert_eq!(path(":8443"), "/");
        assert_eq!(path(":8443?x=1#f"), "/?x=1");
    }
    #[test]
    fn paths_stay_and_fragments_go() {
        assert_eq!(path("/a/b?x=1#frag"), "/a/b?x=1");
        assert_eq!(path(":443/cal.ics#top"), "/cal.ics");
    }
    #[test]
    fn only_https_is_fetched() {
        for url in ["http://example.com/a", "", "https://", "https:///calendar.ics", "https://?q=empty", "https://site\0/path"] {
            assert!(endpoint(url).is_err(), "{url}");
        }
        let (host, port, path) = endpoint("https://example.org:8443/calendar.ics?q=1#event").unwrap();
        assert_eq!(host.to_string(), "example.org");
        assert_eq!(port, 8443);
        assert_eq!(path.to_string(), "/calendar.ics?q=1");
    }
}
