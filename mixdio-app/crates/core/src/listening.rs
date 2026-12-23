// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Local listening history: what counts as a play, and reports over a period of time.
//!
//! Everything here stays in the library database. Nothing is sent anywhere.

use crate::library::Library;
use anyhow::Result;
use rusqlite::params;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::PathBuf,
};

/// Shorter encounters, such as skipping through a queue, are not worth remembering.
const MINIMUM_SECONDS: f64 = 5.;
/// Playback positions arrive several times a second, so a larger step is a seek.
const LARGEST_STEP: f64 = 3.;
/// Long tracks count as played after this much listening, even before the halfway point.
const LONG_TRACK_SECONDS: f64 = 240.;
const RANKED: usize = 10;

/// One period of listening to one track.
#[derive(Clone, Debug, PartialEq)]
pub struct Listen {
    pub song_id: i64,
    /// Unix time when the track started.
    pub started_at: i64,
    /// Seconds of the track actually heard, excluding parts skipped by seeking.
    pub seconds: f64,
    /// Whether enough was heard to count as a play.
    pub counted: bool,
}

/// Follows playback of the current track and decides when it counts as played: after half of it,
/// or four minutes, whichever comes first.
#[derive(Debug, Default)]
pub struct Tracker {
    current: Option<Listen>,
    duration: f64,
    position: f64,
}

impl Tracker {
    /// Begin a track, returning what was heard of the previous one.
    pub fn start(
        &mut self,
        song_id: i64,
        duration: f64,
        position: f64,
        now: i64,
    ) -> Option<Listen> {
        if position > LARGEST_STEP
            && self
                .current
                .as_ref()
                .is_some_and(|current| current.song_id == song_id)
        {
            // The same track reloaded partway, such as after changing the output device.
            self.position = position;
            return None;
        }
        let finished = self.finish();
        self.current = Some(Listen {
            song_id,
            started_at: now,
            seconds: 0.,
            counted: false,
        });
        self.duration = duration;
        self.position = position;
        finished
    }

    /// Follow the playback position. Returns the track the moment it counts as played.
    pub fn advance(&mut self, position: f64) -> Option<i64> {
        let step = position - self.position;
        self.position = position;
        let current = self.current.as_mut()?;
        if !(step > 0. && step <= LARGEST_STEP) {
            return None;
        }
        current.seconds += step;
        let needed = if self.duration > 0. {
            (self.duration / 2.).min(LONG_TRACK_SECONDS)
        } else {
            30.
        };
        if current.counted || current.seconds < needed {
            return None;
        }
        current.counted = true;
        Some(current.song_id)
    }

    /// End the current track. Returns nothing if it was barely heard.
    pub fn finish(&mut self) -> Option<Listen> {
        self.current
            .take()
            .filter(|listen| listen.counted || listen.seconds >= MINIMUM_SECONDS)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Period {
    Week,
    #[default]
    Month,
    Year,
    AllTime,
}

impl Period {
    pub const ALL: [Self; 4] = [Self::Week, Self::Month, Self::Year, Self::AllTime];

    pub fn label(self) -> &'static str {
        match self {
            Self::Week => "7 days",
            Self::Month => "30 days",
            Self::Year => "12 months",
            Self::AllTime => "All time",
        }
    }

    /// First local day of the period ending today, as days since 1970.
    fn first_day(self, today: i64) -> Option<i64> {
        match self {
            Self::Week => Some(today - 6),
            Self::Month => Some(today - 29),
            Self::Year => {
                let (year, month, _) = civil_from_days(today);
                Some(month_start(year, month - 11))
            }
            Self::AllTime => None,
        }
    }
}

/// One bar of the activity chart.
#[derive(Clone, Debug, PartialEq)]
pub struct Bucket {
    /// Short axis label, such as `12` or `Mar`.
    pub label: String,
    /// Full label, such as `12 Mar 2026`.
    pub name: String,
    pub seconds: f64,
    pub plays: usize,
}

/// A ranked track, artist, or album.
#[derive(Clone, Debug, PartialEq)]
pub struct Ranked {
    pub title: String,
    pub subtitle: String,
    pub cover: Option<PathBuf>,
    pub plays: usize,
    pub seconds: f64,
    /// The track, when it is still in the library.
    pub song_id: Option<i64>,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub period: Period,
    pub seconds: f64,
    /// Listening time of the equally long period before this one, when there was any.
    pub previous_seconds: Option<f64>,
    pub plays: usize,
    /// Tracks left before they counted as played.
    pub skips: usize,
    pub tracks: usize,
    pub artists: usize,
    pub buckets: Vec<Bucket>,
    /// Seconds heard in each hour of the day.
    pub hours: Vec<f64>,
    pub top_tracks: Vec<Ranked>,
    pub top_artists: Vec<Ranked>,
    pub top_albums: Vec<Ranked>,
    /// Consecutive days with music up to today or yesterday, over the whole history.
    pub streak: usize,
    pub longest_streak: usize,
    /// Local date of the first remembered listen.
    pub since: Option<String>,
}

impl Report {
    pub fn is_empty(&self) -> bool {
        self.plays == 0 && self.skips == 0
    }

    /// Hour of the day with the most listening.
    pub fn favorite_hour(&self) -> Option<usize> {
        (0..self.hours.len())
            .max_by(|a, b| {
                self.hours[*a]
                    .total_cmp(&self.hours[*b])
                    // Prefer the earlier hour on a tie.
                    .then(b.cmp(a))
            })
            .filter(|hour| self.hours[*hour] > 0.)
    }
}

/// A listen joined with the track's current tags, falling back to those saved with it.
struct Heard {
    day: i64,
    hour: usize,
    seconds: f64,
    counted: bool,
    song_id: Option<i64>,
    title: String,
    artist: String,
    album: String,
    album_artist: String,
    cover: Option<PathBuf>,
}

#[derive(Default)]
struct Total {
    plays: usize,
    seconds: f64,
    cover: Option<PathBuf>,
    song_id: Option<i64>,
}

impl Total {
    fn add(&mut self, heard: &Heard) {
        self.plays += usize::from(heard.counted);
        self.seconds += heard.seconds;
        if self.cover.is_none() {
            self.cover.clone_from(&heard.cover);
        }
        self.song_id = self.song_id.or(heard.song_id);
    }
}

fn rank<K>(
    totals: HashMap<K, Total>,
    describe: impl Fn(&K, &Total) -> (String, String),
) -> Vec<Ranked> {
    let mut ranked: Vec<_> = totals
        .into_iter()
        .filter(|(_, total)| total.plays > 0)
        .map(|(key, total)| {
            let (title, subtitle) = describe(&key, &total);
            Ranked {
                title,
                subtitle,
                cover: total.cover,
                plays: total.plays,
                seconds: total.seconds,
                song_id: total.song_id,
            }
        })
        .collect();
    ranked.sort_by(|a, b| {
        b.plays
            .cmp(&a.plays)
            .then(b.seconds.total_cmp(&a.seconds))
            .then_with(|| a.title.cmp(&b.title))
            .then_with(|| a.subtitle.cmp(&b.subtitle))
    });
    ranked.truncate(RANKED);
    ranked
}

impl Library {
    /// Remember a listen. Tags are saved with it so the history outlives removed files.
    pub fn add_listen(&mut self, listen: &Listen) -> Result<()> {
        self.connection.execute(
            "INSERT INTO listens(song_id,title,artist,album,album_artist,started_at,seconds,counted)
             SELECT id,title,artist,album,album_artist,?2,?3,?4 FROM songs WHERE id=?1",
            params![
                listen.song_id,
                listen.started_at,
                listen.seconds,
                listen.counted
            ],
        )?;
        Ok(())
    }

    /// Forget all listening: the history itself, play counts, and recently played tracks.
    pub fn clear_listening(&mut self) -> Result<()> {
        let tx = self.connection.transaction()?;
        tx.execute_batch("DELETE FROM listens; UPDATE songs SET play_count=0,last_played=NULL;")?;
        tx.commit()?;
        Ok(())
    }

    /// Summarize listening during a period ending at `now`, using local calendar days.
    pub fn listening_report(&self, period: Period, now: i64) -> Result<Report> {
        let today: i64 = self.connection.query_row(
            "SELECT CAST(julianday(date(?,'unixepoch','localtime'))-2440587.5 AS INTEGER)",
            [now],
            |row| row.get(0),
        )?;
        let mut statement = self.connection.prepare(
            "SELECT CAST(julianday(date(l.started_at,'unixepoch','localtime'))-2440587.5 AS INTEGER),
                    CAST(strftime('%H',l.started_at,'unixepoch','localtime') AS INTEGER),
                    l.seconds,l.counted,s.id,
                    COALESCE(s.title,l.title),COALESCE(s.artist,l.artist),
                    COALESCE(s.album,l.album),COALESCE(s.album_artist,l.album_artist),s.cover
             FROM listens l LEFT JOIN songs s ON s.id=l.song_id WHERE l.started_at<=?",
        )?;
        let all = statement
            .query_map([now], |row| {
                Ok(Heard {
                    day: row.get(0)?,
                    hour: row.get::<_, i64>(1)?.clamp(0, 23) as usize,
                    seconds: row.get(2)?,
                    counted: row.get(3)?,
                    song_id: row.get(4)?,
                    title: row.get(5)?,
                    artist: row.get(6)?,
                    album: row.get(7)?,
                    album_artist: row.get(8)?,
                    cover: row
                        .get::<_, Option<String>>(9)?
                        .map(|path| crate::library::decode_path(&path)),
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(summarize(&all, period, today))
    }
}

fn summarize(all: &[Heard], period: Period, today: i64) -> Report {
    let mut report = Report {
        period,
        hours: vec![0.; 24],
        ..Default::default()
    };
    let days: HashSet<i64> = all.iter().filter(|h| h.counted).map(|h| h.day).collect();
    (report.streak, report.longest_streak) = streaks(&days, today);
    let Some(first) = all.iter().map(|heard| heard.day).min() else {
        return report;
    };
    report.since = Some(day_name(first));
    let start = period.first_day(today).unwrap_or(first);
    if period != Period::AllTime {
        let length = today - start + 1;
        let previous: f64 = all
            .iter()
            .filter(|heard| (start - length..start).contains(&heard.day))
            .map(|heard| heard.seconds)
            .sum();
        report.previous_seconds = (previous > 0.).then_some(previous);
    }

    let mut buckets = Buckets::new(period, start, today);
    let mut tracks: HashMap<(&str, &str), Total> = HashMap::new();
    let mut albums: HashMap<(&str, &str), Total> = HashMap::new();
    // Artists are credited individually and matched without regard to case.
    let mut artists: HashMap<String, (String, Total)> = HashMap::new();
    for heard in all.iter().filter(|heard| heard.day >= start) {
        report.seconds += heard.seconds;
        report.plays += usize::from(heard.counted);
        report.skips += usize::from(!heard.counted);
        report.hours[heard.hour] += heard.seconds;
        buckets.add(heard);
        tracks
            .entry((&heard.title, &heard.artist))
            .or_default()
            .add(heard);
        if heard.album != "Unknown Album" {
            albums
                .entry((&heard.album, &heard.album_artist))
                .or_default()
                .add(heard);
        }
        for artist in crate::model::split_multi_value(&heard.artist) {
            if artist != "Unknown Artist" {
                artists
                    .entry(artist.to_lowercase())
                    .or_insert_with(|| (artist, Total::default()))
                    .1
                    .add(heard);
            }
        }
    }
    report.tracks = tracks.values().filter(|total| total.plays > 0).count();
    report.artists = artists
        .values()
        .filter(|(_, total)| total.plays > 0)
        .count();
    report.buckets = buckets.finish();
    report.top_tracks = rank(tracks, |(title, artist), _| {
        ((*title).to_owned(), (*artist).to_owned())
    });
    report.top_albums = rank(albums, |(album, artist), _| {
        ((*album).to_owned(), (*artist).to_owned())
    });
    report.top_artists = rank(
        artists.into_values().collect::<HashMap<String, Total>>(),
        |artist, total| (artist.clone(), time_label(total.seconds)),
    );
    report
}

/// Current and longest runs of consecutive days. Today may still be silent.
fn streaks(days: &HashSet<i64>, today: i64) -> (usize, usize) {
    let run = |mut day: i64| {
        let mut length = 0;
        while days.contains(&day) {
            length += 1;
            day -= 1;
        }
        length
    };
    let current = run(today).max(run(today - 1));
    let longest = days
        .iter()
        .filter(|day| !days.contains(&(**day + 1)))
        .map(|day| run(*day))
        .max()
        .unwrap_or(0);
    (current, longest)
}

/// Chart bars covering the whole period, including silent ones.
struct Buckets {
    unit: Unit,
    bars: BTreeMap<i64, Bucket>,
}

#[derive(Clone, Copy)]
enum Unit {
    Day,
    Month,
    Year,
}

impl Buckets {
    fn new(period: Period, start: i64, today: i64) -> Self {
        let unit = match period {
            Period::Week | Period::Month => Unit::Day,
            Period::Year => Unit::Month,
            Period::AllTime => match today - start {
                ..=31 => Unit::Day,
                32..=730 => Unit::Month,
                _ => Unit::Year,
            },
        };
        let mut bars = BTreeMap::new();
        for day in start..=today {
            bars.entry(unit.key(day)).or_insert_with(|| {
                let (year, month, date) = civil_from_days(day);
                let month = month_name(month);
                let (label, name) = match unit {
                    Unit::Day => (date.to_string(), day_name(day)),
                    Unit::Month => (month.to_owned(), format!("{month} {year}")),
                    Unit::Year => (year.to_string(), year.to_string()),
                };
                Bucket {
                    label,
                    name,
                    seconds: 0.,
                    plays: 0,
                }
            });
        }
        Self { unit, bars }
    }

    fn add(&mut self, heard: &Heard) {
        if let Some(bar) = self.bars.get_mut(&self.unit.key(heard.day)) {
            bar.seconds += heard.seconds;
            bar.plays += usize::from(heard.counted);
        }
    }

    fn finish(self) -> Vec<Bucket> {
        self.bars.into_values().collect()
    }
}

impl Unit {
    fn key(self, day: i64) -> i64 {
        let (year, month, _) = civil_from_days(day);
        match self {
            Self::Day => day,
            Self::Month => year * 12 + month,
            Self::Year => year,
        }
    }
}

/// A short age for a column, such as `5 h ago` or, further back, `Mar 2024`.
pub fn age_label(time: i64, now: i64) -> String {
    let seconds = (now - time).max(0);
    let days = seconds / 86_400;
    if seconds < 3600 {
        "Just now".into()
    } else if days == 0 {
        format!("{} h ago", seconds / 3600)
    } else if days < 14 {
        format!("{} ago", crate::model::count_label(days as usize, "day"))
    } else if days < 70 {
        format!("{} weeks ago", days / 7)
    } else {
        let (year, month, _) = civil_from_days(time.div_euclid(86_400));
        format!("{} {year}", month_name(month))
    }
}

fn month_name(month: i64) -> &'static str {
    const NAMES: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    NAMES[(month - 1).rem_euclid(12) as usize]
}

fn day_name(day: i64) -> String {
    let (year, month, date) = civil_from_days(day);
    format!("{date} {} {year}", month_name(month))
}

/// Year, month, and day of a day counted from 1970 in the proleptic Gregorian calendar.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    // Count from March so the leap day ends the year, in 400-year cycles of 146,097 days.
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let date = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    (year_of_era + era * 400 + i64::from(month <= 2), month, date)
}

/// First day of a month. `month` may fall outside 1 to 12 to reach neighbouring years.
fn month_start(year: i64, month: i64) -> i64 {
    let year = year + (month - 1).div_euclid(12);
    let month = (month - 1).rem_euclid(12) + 1;
    let shifted_year = if month <= 2 { year - 1 } else { year };
    let era = shifted_year.div_euclid(400);
    let year_of_era = shifted_year.rem_euclid(400);
    let shifted_month = (month + 9) % 12;
    let day_of_year = (153 * shifted_month + 2) / 5;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// `3 h 12 min`, `45 min`, or `30 s`.
pub fn time_label(seconds: f64) -> String {
    let seconds = seconds.max(0.).round() as u64;
    match (seconds / 3600, seconds / 60 % 60) {
        (0, 0) => format!("{seconds} s"),
        (0, minutes) => format!("{minutes} min"),
        (hours, 0) => format!("{hours} h"),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(tracker: &mut Tracker, from: f64, to: f64) -> Option<i64> {
        let mut counted = None;
        let mut position = from;
        while position < to {
            position = (position + 0.5).min(to);
            counted = counted.or(tracker.advance(position));
        }
        counted
    }

    #[test]
    fn ages_stay_short_and_fall_back_to_the_month() {
        const DAY: i64 = 86_400;
        let now = 1_766_448_000; // 23 December 2025
        for (age, label) in [
            (-5, "Just now"),
            (30, "Just now"),
            (5 * 3600, "5 h ago"),
            (DAY, "1 day ago"),
            (13 * DAY, "13 days ago"),
            (15 * DAY, "2 weeks ago"),
            (100 * DAY, "Sep 2025"),
        ] {
            assert_eq!(super::age_label(now - age, now), label);
        }
    }

    #[test]
    fn half_a_track_counts_once_and_seeking_does_not() {
        let mut tracker = Tracker::default();
        assert_eq!(tracker.start(7, 100., 0., 1_000), None);
        assert_eq!(play(&mut tracker, 0., 30.), None);
        // Jumping ahead is not listening.
        assert_eq!(tracker.advance(90.), None);
        assert_eq!(play(&mut tracker, 90., 100.), None);
        assert_eq!(tracker.advance(10.), None);
        assert_eq!(play(&mut tracker, 10., 25.), Some(7));
        assert_eq!(play(&mut tracker, 25., 60.), None);
        let listen = tracker.finish().unwrap();
        assert!(listen.counted);
        assert_eq!(listen.started_at, 1_000);
        assert!((listen.seconds - 90.).abs() < 1e-6, "{}", listen.seconds);
        assert_eq!(tracker.finish(), None);
    }

    #[test]
    fn long_tracks_count_after_four_minutes_and_brief_ones_are_forgotten() {
        let mut tracker = Tracker::default();
        tracker.start(1, 3_600., 0., 0);
        assert_eq!(play(&mut tracker, 0., 239.), None);
        assert_eq!(play(&mut tracker, 239., 241.), Some(1));
        tracker.start(2, 200., 0., 0);
        play(&mut tracker, 0., 3.);
        assert_eq!(tracker.start(3, 200., 0., 0), None);
        play(&mut tracker, 0., 20.);
        let skipped = tracker.finish().unwrap();
        assert!(!skipped.counted && skipped.song_id == 3);
    }

    #[test]
    fn reloading_partway_continues_the_same_listen() {
        let mut tracker = Tracker::default();
        tracker.start(1, 100., 0., 5);
        play(&mut tracker, 0., 40.);
        assert_eq!(tracker.start(1, 100., 40., 60), None);
        assert_eq!(play(&mut tracker, 40., 55.), Some(1));
        // Starting over is a new listen.
        let first = tracker.start(1, 100., 0., 90).unwrap();
        assert_eq!((first.started_at, first.counted), (5, true));
    }

    #[test]
    fn calendar_conversions_round_trip() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(day_name(20_809), "22 Dec 2026");
        assert_eq!(civil_from_days(19_782), (2024, 2, 29));
        for (year, month) in [(1970, 1), (2000, 2), (2024, 3), (2100, 12)] {
            assert_eq!(civil_from_days(month_start(year, month)), (year, month, 1));
        }
        assert_eq!(month_start(2026, -10), month_start(2025, 2));
        assert_eq!(month_start(2026, 13), month_start(2027, 1));
    }

    #[test]
    fn streaks_survive_a_silent_morning() {
        let days = HashSet::from([10, 11, 12, 20, 21]);
        assert_eq!(streaks(&days, 21), (2, 3));
        assert_eq!(streaks(&days, 22), (2, 3));
        assert_eq!(streaks(&days, 23), (0, 3));
        assert_eq!(streaks(&HashSet::new(), 5), (0, 0));
    }

    #[test]
    fn listening_time_is_readable() {
        assert_eq!(time_label(30.), "30 s");
        assert_eq!(time_label(45. * 60.), "45 min");
        assert_eq!(time_label(7_200.), "2 h");
        assert_eq!(time_label(11_520.), "3 h 12 min");
    }
}
