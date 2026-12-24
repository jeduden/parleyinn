use super::*;

#[test]
fn only_a_link_to_what_a_process_uses_leads_out() {
    for name in [
        "/proc/self/cwd",
        "/proc/7/root",
        "/proc/thread-self/exe",
        "/proc/self/fd/3",
        "/proc/7/map_files/5-6",
        "/proc/7/task/8/cwd",
        "/proc/7/task/8/fd/3",
        "/dev/fd/3",
        "/dev/stdin",
        "/dev/stdout",
        "/dev/stderr",
    ] {
        assert!(leads_out(name), "{name}");
    }
    for name in [
        "/proc/self",
        "/proc/self/maps",
        "/proc/self/fd",
        "/proc/self/fd/3/f",
        "/proc/7/task/8",
        "/proc/cwd",
        "/dev/fd",
        "/dev/null",
        "/sys/self/cwd",
        "/w/fd/3",
        "/w/proc/self/cwd",
    ] {
        assert!(!leads_out(name), "{name}");
    }
}

#[test]
fn a_link_to_where_the_process_itself_stands_is_followed() {
    for (name, to) in [
        ("/proc/self/cwd/d/f", "/w/d/f"),
        ("/proc/self/cwd//f", "/w/f"),
        ("/proc/self/cwd", "/w"),
        ("/proc/thread-self/cwd/f", "/w/f"),
        ("/proc/self/root/d/f", "/d/f"),
        ("/proc/self/root", "/"),
    ] {
        assert_eq!(followed(name, "/w"), to, "{name}");
    }
    // Where any other link leads is not known here.
    for name in [
        "/proc/self/fd/3/f",
        "/proc/self/cwds/f",
        "/proc/self",
        "/proc/7/cwd/f",
        "/w/proc/self/cwd/f",
        "cwd/f",
        "",
    ] {
        assert_eq!(followed(name, "/w"), name);
    }
}

#[test]
fn only_what_is_under_the_three_roots_is_the_running_systems() {
    for name in ["/proc", "/proc/self/maps", "/sys/block", "/dev/null"] {
        assert!(volatile(name), "{name}");
    }
    for name in ["/process", "/w/proc", "/", "/device"] {
        assert!(!volatile(name), "{name}");
    }
}

#[test]
fn only_the_devices_that_hold_no_file_are_harmless() {
    // Judged by name alone: the machine's devices are not read.
    for name in ["/dev/null", "/dev/urandom", "/dev/fd/0", "/proc/version"] {
        assert!(harmless(name), "{name}");
    }
    for name in ["/dev/kmsg", "/dev/sda", "/dev/nullx"] {
        assert!(!harmless(name), "{name}");
    }
}
