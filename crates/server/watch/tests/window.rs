//! The window one Cron tick polls: every site is asked in turn, none twice in a round, and a
//! window larger than the list is the list.

#![allow(clippy::unwrap_used, reason = "tests stop at the first surprise")]

extern crate uses_ink_watch as watch;

use watch::Window;

#[test]
fn windows_that_move_on_by_their_size_cover_every_site_once_per_round() {
    let sites: Vec<u32> = (0..7).collect();
    let size = 3;
    let mut asked = Vec::new();
    for tick in 0..7 {
        asked.extend(Window { start: tick * size, size }.of(sites.clone()));
    }
    // 21 asks over 7 sites: each is asked three times, and no window holds a site twice
    for site in &sites {
        assert_eq!(asked.iter().filter(|asked| *asked == site).count(), 3, "site {site}");
    }
    for tick in 0..7 {
        let window = Window { start: tick * size, size }.of(sites.clone());
        let mut once = window.clone();
        once.sort_unstable();
        once.dedup();
        assert_eq!(once.len(), window.len());
    }
}

#[test]
fn a_window_larger_than_the_list_is_the_list_and_an_empty_list_has_no_window() {
    let sites = vec!["a", "b"];
    assert_eq!(Window { start: 5, size: 10 }.of(sites.clone()), ["b", "a"]);
    assert_eq!(Window { start: 0, size: 0 }.of(sites), Vec::<&str>::new());
    assert_eq!(Window { start: 3, size: 4 }.of(Vec::<u8>::new()), Vec::<u8>::new());
}
