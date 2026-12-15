//! The product owners' data folder (`data/`), read as `eval/eval.mjs` reads it: `places.json`,
//! `menu_items.json`, `travel_time_matrix.json` and the dev set's frozen `weather.json`.

use std::{collections::HashMap, fs, path::Path};

use anyhow::{Context, bail};
use chrono::{Datelike, NaiveDate};
use serde::Deserialize;
use serde_json::Value;

use crate::agent::model::{MenuItem, Place};

const WEEKDAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
const DAY: u32 = 24 * 60;

/// The data a plan is made and checked against.
#[derive(Debug, Default)]
pub struct Dataset {
    /// In the order of `places.json`, so every run ranks ties the same way.
    pub places: Vec<Place>,
    index: HashMap<String, usize>,
    /// Menu items of each place, cheapest first.
    menus: HashMap<String, Vec<MenuItem>>,
    items: HashMap<String, MenuItem>,
    nodes: HashMap<String, usize>,
    minutes: Vec<Vec<Option<u32>>>,
    /// Chance of rain in percent for each hour 0..23; `None` when the hour has no value.
    rain: HashMap<String, Vec<Option<u8>>>,
}

#[derive(Deserialize)]
struct Matrix {
    place_ids: Vec<String>,
    minutes: Vec<Vec<Value>>,
}

#[derive(Deserialize)]
struct Weather {
    days: HashMap<String, WeatherDay>,
}

#[derive(Deserialize)]
struct WeatherDay {
    rain: Vec<Value>,
}

fn read<T: serde::de::DeserializeOwned>(dir: &Path, name: &str) -> anyhow::Result<T> {
    let path = dir.join(name);
    let text = fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))
}

/// "2026-12-14" → "mon".
pub fn weekday(date: NaiveDate) -> &'static str {
    WEEKDAYS
        .get(date.weekday().num_days_from_monday() as usize)
        .copied()
        .unwrap_or("mon")
}

impl Dataset {
    pub fn load(dir: &Path) -> anyhow::Result<Self> {
        let places: Vec<Place> = read(dir, "places.json")?;
        let menu: Vec<MenuItem> = read(dir, "menu_items.json")?;
        let matrix: Matrix = read(dir, "travel_time_matrix.json")?;
        let weather: Weather = read(dir, "weather.json")?;

        let mut minutes = Vec::with_capacity(matrix.minutes.len());
        for row in &matrix.minutes {
            if row.len() != matrix.place_ids.len() {
                bail!("travel_time_matrix.json is not square");
            }
            minutes.push(
                row.iter()
                    .map(|v| v.as_u64().and_then(|m| u32::try_from(m).ok()))
                    .collect(),
            );
        }
        let rain = weather
            .days
            .into_iter()
            .map(|(date, d)| {
                let hours = d
                    .rain
                    .iter()
                    .map(|v| v.as_u64().and_then(|p| u8::try_from(p).ok()))
                    .collect();
                (date, hours)
            })
            .collect();
        Ok(Self::new(places, menu, matrix.place_ids, minutes, rain))
    }

    pub fn new(
        places: Vec<Place>,
        menu: Vec<MenuItem>,
        nodes: Vec<String>,
        minutes: Vec<Vec<Option<u32>>>,
        rain: HashMap<String, Vec<Option<u8>>>,
    ) -> Self {
        let index = places
            .iter()
            .enumerate()
            .map(|(i, p)| (p.id.clone(), i))
            .collect();
        let mut menus: HashMap<String, Vec<MenuItem>> = HashMap::new();
        for m in &menu {
            menus.entry(m.place_id.clone()).or_default().push(m.clone());
        }
        for list in menus.values_mut() {
            list.sort_by(|a, b| {
                a.price_vnd
                    .cmp(&b.price_vnd)
                    .then(a.item_id.cmp(&b.item_id))
            });
        }
        Self {
            places,
            index,
            menus,
            items: menu.into_iter().map(|m| (m.item_id.clone(), m)).collect(),
            nodes: nodes.into_iter().enumerate().map(|(i, n)| (n, i)).collect(),
            minutes,
            rain,
        }
    }

    pub fn place(&self, id: &str) -> Option<&Place> {
        self.index.get(id).and_then(|&i| self.places.get(i))
    }

    pub fn item(&self, id: &str) -> Option<&MenuItem> {
        self.items.get(id)
    }

    /// The menu of a place, cheapest first.
    pub fn menu(&self, place: &str) -> &[MenuItem] {
        self.menus.get(place).map_or(&[], Vec::as_slice)
    }

    /// A place can be a candidate when it has opening hours and at least one menu item.
    pub fn is_candidate(&self, place: &Place) -> bool {
        place.has_hours() && !self.menu(&place.id).is_empty()
    }

    /// One of the interest codes the places carry (`history`, `street_food`, ...).
    pub fn is_interest_code(&self, code: &str) -> bool {
        self.places
            .iter()
            .any(|p| p.interests.iter().any(|c| c == code))
    }

    pub fn is_node(&self, id: &str) -> bool {
        self.nodes.contains_key(id)
    }

    /// Motorbike minutes; `None` when there is no known route.
    pub fn travel(&self, from: &str, to: &str) -> Option<u32> {
        let (&r, &c) = (self.nodes.get(from)?, self.nodes.get(to)?);
        self.minutes.get(r)?.get(c).copied().flatten()
    }

    /// Hourly chance of rain of `date`, when the data has that day.
    pub fn rain(&self, date: &str) -> Option<&[Option<u8>]> {
        self.rain.get(date).map(Vec::as_slice)
    }

    /// Opening periods of `place` on `date`, in minutes 0..=1440, merged. A period past midnight
    /// (`["19:00","26:00"]`) is open until 24:00 that day and 00:00–02:00 the next, as the eval
    /// reads it.
    pub fn open_periods(&self, place: &Place, date: NaiveDate) -> Vec<(u32, u32)> {
        let today = weekday(date);
        let yesterday = weekday(date.pred_opt().unwrap_or(date));
        let mut out: Vec<(u32, u32)> = place
            .ranges(today)
            .into_iter()
            .filter(|(o, _)| *o < DAY)
            .map(|(o, c)| (o, c.min(DAY)))
            .collect();
        out.extend(
            place
                .ranges(yesterday)
                .into_iter()
                .filter(|(o, c)| *o < DAY && *c > DAY)
                .map(|(_, c)| (0, (c - DAY).min(DAY))),
        );
        out.sort_unstable();
        let mut merged: Vec<(u32, u32)> = Vec::with_capacity(out.len());
        for (o, c) in out {
            match merged.last_mut() {
                Some(last) if o <= last.1 => last.1 = last.1.max(c),
                _ => merged.push((o, c)),
            }
        }
        merged
    }
}
