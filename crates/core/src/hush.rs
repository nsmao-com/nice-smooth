//! One switch that puts several things out at once, and knows which of them were out before.

/// Whether all of them are out; `None` when there are none. Each has its name, and whether it is out.
pub fn out(all: &[(String, bool)]) -> Option<bool> {
    (!all.is_empty()).then(|| all.iter().all(|x| x.1))
}

/// The ones that we put out: those that were out before stay so.
#[derive(Default)]
pub struct Hush(Vec<String>);
impl Hush {
    /// The ones to switch now.
    pub fn set(&mut self, all: &[(String, bool)], quiet: bool) -> Vec<String> {
        let other: Vec<String> = all.iter().filter(|x| x.1 != quiet).map(|x| x.0.clone()).collect();
        if quiet {
            self.0.extend(other.iter().cloned());
            return other;
        }
        let ours = std::mem::take(&mut self.0);
        // A missing or manually restored device is not permission to turn on the rest.
        if ours.is_empty() {
            other
        } else {
            other.into_iter().filter(|x| ours.contains(x)).collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn all(v: &[(&str, bool)]) -> Vec<(String, bool)> {
        v.iter().map(|(n, m)| (n.to_string(), *m)).collect()
    }
    #[test]
    fn quiet_only_when_none_is_left() {
        assert_eq!(out(&[]), None);
        assert_eq!(out(&all(&[("a", true), ("b", false)])), Some(false));
        assert_eq!(out(&all(&[("a", true), ("b", true)])), Some(true));
    }
    #[test]
    fn disconnected_or_manually_restored_devices_do_not_enable_unrelated_ones() {
        let mut h = Hush::default();
        assert_eq!(h.set(&all(&[("usb", false), ("internal", true)]), true), ["usb"]);
        assert!(h.set(&all(&[("internal", true)]), false).is_empty());
        let radios = all(&[("wifi", false), ("bluetooth", true)]);
        assert_eq!(h.set(&radios, true), ["wifi"]);
        assert!(h.set(&radios, false).is_empty());
        assert_eq!(h.set(&radios, false), ["bluetooth"]);
    }
    #[test]
    fn what_was_out_before_stays_so() {
        let mut h = Hush::default();
        assert_eq!(h.set(&all(&[("a", false), ("b", true)]), true), ["a"]);
        // One that was plugged in since.
        assert_eq!(h.set(&all(&[("a", true), ("b", true), ("c", false)]), true), ["c"]);
        assert_eq!(h.set(&all(&[("a", true), ("b", true), ("c", true)]), false), ["a", "c"]);
        assert_eq!(h.set(&all(&[("a", true), ("b", true)]), false), ["a", "b"], "by somebody else");
    }
}
