use crate::media::{self, Activity};
use crate::platform::Capture;
use quill_core::campaigns::Campaign;
#[cfg(not(target_os = "macos"))]
use std::io::Read;
use std::{
    collections::BTreeSet,
    io::{self, Write},
    process::{Child, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use tokio::sync::mpsc::UnboundedSender;
use uuid::Uuid;

pub(crate) const WIDTH: usize = 1440;
pub(crate) const HEIGHT: usize = 900;

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Configuration {
    pub bindings: crate::identity::Bindings,
    pub campaigns: Vec<Campaign>,
    pub ignored: Vec<String>,
    pub selected: Option<Uuid>,
    pub guest_session: Option<Uuid>,
}

impl Configuration {
    // Hold the configuration lock through both operations. A slow OCR pass
    // must never restore an earlier recording's activity after it is cleared.
    pub(crate) fn replace(&mut self, next: Self, activity: &Mutex<Activity>) {
        if *self != next {
            *self = next;
            if let Ok(mut active) = activity.lock() {
                *active = Activity::default();
            }
        }
    }

    fn publish(&self, source: &Self, activity: &Mutex<Activity>, next: Activity) -> bool {
        if self == source
            && let Ok(mut active) = activity.lock()
        {
            *active = next;
            return true;
        }
        false
    }
}

pub enum Message {
    Campaign(Uuid),
    Status(String),
}

pub struct Monitor(Option<Child>);

impl Monitor {
    pub fn start(
        #[cfg(target_os = "macos")] capture: &mut Capture,
        #[cfg(not(target_os = "macos"))] capture: &Capture,
        activity: Arc<Mutex<Activity>>,
        configuration: Arc<Mutex<Configuration>>,
        events: UnboundedSender<Message>,
    ) -> Self {
        #[cfg(target_os = "macos")]
        let (child, pending) = {
            let Some(frames) = capture.frames.take() else {
                let _ = events.send(Message::Status(
                    crate::i18n::tr("Speaker detection is already running.").into(),
                ));
                return Self(None);
            };
            (None, frames)
        };
        #[cfg(not(target_os = "macos"))]
        let (child, pending) = {
            #[cfg(windows)]
            let command = capture.frames(WIDTH, HEIGHT);
            #[cfg(target_os = "linux")]
            let command: io::Result<_> = Ok(capture.frames(WIDTH, HEIGHT));
            let mut child = match command.and_then(|mut cmd| cmd.stdout(Stdio::piped()).spawn()) {
                Ok(child) => child,
                Err(error) => {
                    let _ = events.send(Message::Status(crate::i18n::tr_format!(
                        "Could not start the speaker detection video reader. {error}",
                        [error]
                    )));
                    return Self(None);
                }
            };
            let mut output = child.stdout.take().expect("Screen frame output was piped");
            let (frames, pending) = std::sync::mpsc::sync_channel(1);
            thread::spawn(move || {
                let mut pixels = vec![0; WIDTH * HEIGHT * 3];
                while output.read_exact(&mut pixels).is_ok() {
                    match frames.try_send(pixels) {
                        Ok(()) => pixels = vec![0; WIDTH * HEIGHT * 3],
                        Err(std::sync::mpsc::TrySendError::Full(frame)) => pixels = frame,
                        Err(std::sync::mpsc::TrySendError::Disconnected(_)) => break,
                    }
                }
            });
            (Some(child), pending)
        };
        thread::spawn(move || {
            let mut processor = Detector {
                configuration: Configuration::default(),
                routed: None,
                next_route: Instant::now(),
                names: Vec::new(),
            };
            let mut saw_frame = false;
            while let Ok(pixels) = pending.recv() {
                saw_frame = true;
                if let Ok(current) = configuration.lock()
                    && processor.configuration != *current
                {
                    processor.configuration = current.clone();
                    processor.names.clear();
                }
                let result = processor.observe(&pixels);
                match result {
                    Ok((observation, campaign)) => {
                        if configuration.lock().is_ok_and(|current| {
                            current.publish(&processor.configuration, &activity, observation)
                        }) && let Some(id) = campaign
                        {
                            let _ = events.send(Message::Campaign(id));
                        }
                    }
                    Err(error) => {
                        let _ = events.send(Message::Status(crate::i18n::tr_format!(
                            "Speaker detection is unavailable. {error}",
                            [error]
                        )));
                        break;
                    }
                }
            }
            if !saw_frame {
                let _ = events.send(Message::Status(
                    crate::i18n::tr("Speaker detection did not receive Discord video frames.")
                        .into(),
                ));
            }
            if let Ok(mut published) = activity.lock() {
                *published = Activity::default();
            }
        });
        Self(child)
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[derive(Clone, Copy)]
struct Rect {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

impl Rect {
    fn expand_right(self) -> Self {
        let x = (self.x + self.w + 2).min(WIDTH - 1);
        Self {
            x,
            y: self.y.saturating_sub(1),
            w: (self.w * 10).clamp(140, 370).min(WIDTH - x),
            h: self.h.min(HEIGHT - self.y),
        }
    }
}

fn indicators(rgb: &[u8]) -> Vec<Rect> {
    let mut mask: Vec<_> = rgb
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| {
            let (r, g, b) = (i16::from(p[0]), i16::from(p[1]), i16::from(p[2]));
            g > 105 && g - r > 36 && g - b > 16
        })
        .collect();
    let mut result = Vec::new();
    let mut component = Vec::new();
    for index in 0..mask.len() {
        if !mask[index] {
            continue;
        }
        component.clear();
        component.push(index);
        mask[index] = false;
        let (mut left, mut right, mut top, mut bottom) = (WIDTH, 0, HEIGHT, 0);
        let mut next = 0;
        while let Some(point) = component.get(next).copied() {
            next += 1;
            let (x, y) = (point % WIDTH, point / WIDTH);
            left = left.min(x);
            right = right.max(x);
            top = top.min(y);
            bottom = bottom.max(y);
            for row in y.saturating_sub(1)..=(y + 1).min(HEIGHT - 1) {
                for column in x.saturating_sub(1)..=(x + 1).min(WIDTH - 1) {
                    let neighbor = row * WIDTH + column;
                    if mask[neighbor] {
                        mask[neighbor] = false;
                        component.push(neighbor);
                    }
                }
            }
        }
        let (w, h) = (right + 1 - left, bottom + 1 - top);
        if w < 12 || h < 12 {
            continue;
        }
        let ratio = w as f64 / h as f64;
        let fill = component.len() as f64 / (w * h) as f64;
        if w <= 125 && h <= 135 && (0.52..=1.68).contains(&ratio) && (0.035..=0.63).contains(&fill)
        {
            let mut sectors = 0_u32;
            let mut border = 0;
            for point in &component {
                let x = (2. * ((point % WIDTH - left) as f64 + 0.5) / w as f64) - 1.;
                let y = (2. * ((point / WIDTH - top) as f64 + 0.5) / h as f64) - 1.;
                if (0.47..=1.37).contains(&(x * x + y * y)) {
                    border += 1;
                    let octant = 4 * u32::from(y < 0.)
                        + 2 * u32::from(x < 0.)
                        + u32::from(x.abs() > y.abs());
                    sectors |= 1 << octant;
                }
            }
            if sectors.count_ones() >= 7 && border * 5 >= component.len() * 4 {
                result.push(
                    Rect {
                        x: left,
                        y: top,
                        w,
                        h,
                    }
                    .expand_right(),
                );
            }
        } else if w >= 95 && h >= 55 && fill < 0.22 {
            let mut sides = [0; 4];
            for point in &component {
                let x = point % WIDTH - left;
                let y = point / WIDTH - top;
                if x > w / 8 && x < w * 7 / 8 {
                    sides[0] += usize::from(y < 5);
                    sides[1] += usize::from(y + 5 >= h);
                }
                if y > h / 8 && y < h * 7 / 8 {
                    sides[2] += usize::from(x < 5);
                    sides[3] += usize::from(x + 5 >= w);
                }
            }
            if sides[..2].iter().all(|side| *side >= w / 2)
                && sides[2..].iter().all(|side| *side >= h / 2)
            {
                let height = (h / 3).min(56);
                result.push(Rect {
                    x: left + 7,
                    y: bottom - height,
                    w: (w - 14).min(390),
                    h: height,
                });
            }
        }
    }
    result
}

fn read_region(
    pixels: &[u8],
    area: Rect,
    page: &'static str,
    scale: usize,
    invert: bool,
) -> io::Result<String> {
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = media::command("power-word-quill-media");
        command.arg("ocr").arg(page);
        command
    };
    #[cfg(not(target_os = "macos"))]
    let mut command = {
        let mut command = media::command("tesseract");
        command.args([
            "stdin", "stdout", "-l", "eng", "--psm", page, "--dpi", "144",
        ]);
        command
    };
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut input = child.stdin.take().expect("OCR input was piped");
    let stride = area.w * scale;
    let mut row = vec![0; stride];
    write!(input, "P5\n{stride} {}\n255\n", area.h * scale)?;
    for y in area.y..area.y + area.h {
        for x in 0..area.w {
            let start = (y * WIDTH + area.x + x) * 3;
            let p = &pixels[start..start + 3];
            let gray = (u16::from(p[0]) * 2 + u16::from(p[1]) * 5 + u16::from(p[2])) / 8;
            row[x * scale..(x + 1) * scale].fill(if invert {
                255 - gray as u8
            } else {
                gray as u8
            });
        }
        for _ in 0..scale {
            input.write_all(&row)?;
        }
    }
    drop(input);
    let result = child.wait_with_output()?;
    if !result.status.success() {
        return Err(io::Error::other(
            String::from_utf8_lossy(&result.stderr).trim().to_owned(),
        ));
    }
    Ok(String::from_utf8_lossy(&result.stdout).trim().to_owned())
}

fn normalized(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .filter(|ch| ch.is_alphanumeric())
        .collect()
}

fn differs_by_one(a: &str, b: &str) -> bool {
    let a: Vec<_> = a.chars().collect();
    let b: Vec<_> = b.chars().collect();
    if a.len().abs_diff(b.len()) > 1 {
        return false;
    }
    if a.len() == b.len() {
        return a.iter().zip(&b).filter(|(a, b)| a != b).count() <= 1;
    }
    let (short, long) = if a.len() < b.len() {
        (&a, &b)
    } else {
        (&b, &a)
    };
    let mut at = 0;
    for c in long {
        if short.get(at) == Some(c) {
            at += 1;
        }
    }
    at == short.len()
}

fn roster_name(recognized: &str, members: &[&str]) -> String {
    let read = normalized(recognized);
    let hit = members
        .iter()
        .find(|member| {
            let name = normalized(member);
            !name.is_empty() && read == name
        })
        .or_else(|| {
            members
                .iter()
                .filter(|member| {
                    let name = normalized(member);
                    name.len() > 4 && read.starts_with(&name)
                })
                .max_by_key(|member| normalized(member).len())
        })
        .or_else(|| {
            let mut near = members
                .iter()
                .filter(|member| read.len() >= 5 && differs_by_one(&normalized(member), &read));
            let first = near.next()?;
            near.next().is_none().then_some(first)
        });
    hit.map_or_else(
        || {
            if members.is_empty() {
                recognized.trim().into()
            } else {
                String::new()
            }
        },
        |name| (*name).into(),
    )
}

// Skip full-frame OCR entirely when no campaign has opted into routing.
fn campaign_from_header(
    campaigns: &[Campaign],
    read: impl FnOnce() -> io::Result<String>,
) -> io::Result<Option<Uuid>> {
    let mut candidates = campaigns
        .iter()
        .filter_map(|c| {
            let server = normalized(&c.server_name);
            (!server.is_empty()).then_some((c.id, server))
        })
        .peekable();
    if candidates.peek().is_none() {
        return Ok(None);
    }
    let header = normalized(&read()?);
    let mut matches = candidates.filter_map(|(id, server)| header.contains(&server).then_some(id));
    let first = matches.next();
    Ok(first.filter(|_| matches.next().is_none()))
}

struct Detector {
    configuration: Configuration,
    routed: Option<Uuid>,
    next_route: Instant,
    names: Vec<(Rect, Vec<u8>, String)>,
}

impl Detector {
    fn observe(&mut self, pixels: &[u8]) -> io::Result<(Activity, Option<Uuid>)> {
        let mut new_campaign = None;
        if Instant::now() >= self.next_route {
            self.next_route = Instant::now() + Duration::from_secs(5);
            let candidate = campaign_from_header(&self.configuration.campaigns, || {
                read_region(
                    pixels,
                    Rect {
                        x: 0,
                        y: 0,
                        w: WIDTH,
                        h: HEIGHT,
                    },
                    "11",
                    1,
                    false,
                )
            })?;
            if candidate.is_some() && candidate != self.routed {
                self.routed = candidate;
                new_campaign = candidate;
            }
        }
        let members: Vec<&str> = self
            .configuration
            .campaigns
            .iter()
            .filter(|campaign| {
                self.configuration
                    .selected
                    .or(self.routed)
                    .is_none_or(|id| campaign.id == id)
            })
            .flat_map(|campaign| campaign.channel_members.iter().map(String::as_str))
            .chain(self.configuration.ignored.iter().map(String::as_str))
            .collect();
        let mut active = BTreeSet::new();
        let mut ignored_active = false;
        for rect in indicators(pixels).into_iter().take(8) {
            let sample: Vec<_> = (rect.y..rect.y + rect.h)
                .step_by(3)
                .flat_map(|y| {
                    (rect.x..rect.x + rect.w)
                        .step_by(3)
                        .map(move |x| pixels[(y * WIDTH + x) * 3] / 16)
                })
                .collect();
            let matching = self.names.iter().find(|(previous, old, _)| {
                previous.x.abs_diff(rect.x) < 4
                    && previous.y.abs_diff(rect.y) < 4
                    && old.len() == sample.len()
                    && old.iter().zip(&sample).filter(|(a, b)| a != b).count() < old.len() / 20
            });
            let name = if let Some((_, _, name)) = matching {
                name.clone()
            } else {
                let recognized = read_region(pixels, rect, "7", 2, true)?;
                let result = self
                    .configuration
                    .campaigns
                    .iter()
                    .find(|c| Some(c.id) == self.configuration.selected)
                    .filter(|_| {
                        !self.configuration.bindings.is_empty()
                            && !self
                                .configuration
                                .ignored
                                .iter()
                                .any(|name| normalized(name) == normalized(&recognized))
                    })
                    .and_then(|campaign| {
                        crate::identity::resolve(
                            &campaign.channel_members,
                            &self.configuration.bindings,
                            None,
                            &recognized,
                        )
                    })
                    .map(str::to_owned)
                    .unwrap_or_else(|| roster_name(&recognized, &members));
                if self.names.len() >= 80 {
                    self.names.remove(0);
                }
                self.names.push((rect, sample, result.clone()));
                result
            };
            if name.is_empty() {
                continue;
            }
            if self
                .configuration
                .ignored
                .iter()
                .any(|entry| normalized(entry) == normalized(&name))
            {
                ignored_active = true;
            } else {
                active.insert(name);
            }
        }
        Ok((
            Activity {
                names: active,
                ignored_active,
                observed: Some(Instant::now()),
            },
            new_campaign,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_unique_configured_discord_names_enable_routing() -> io::Result<()> {
        let campaign = |server: &str| Campaign {
            id: Uuid::new_v4(),
            name: "In person".into(),
            server_name: server.into(),
            channel_members: vec![],
            gm: None,
            default_actors: Default::default(),
            character_levels: Default::default(),
        };
        let mut games = vec![campaign(""), campaign(" — ")];
        assert_eq!(campaign_from_header(&games, || unreachable!())?, None);
        games.push(campaign("Lantern Coast"));
        let read = || Ok("Discord · LANTERN COAST".to_string());
        assert_eq!(campaign_from_header(&games, read)?, Some(games[2].id));
        games.push(campaign("Lantern Coast"));
        assert_eq!(campaign_from_header(&games, read)?, None);
        Ok(())
    }

    #[test]
    fn temporary_guest_activity_expires_and_old_frames_cannot_republish_it() {
        let activity = Mutex::new(Activity::default());
        let old = Configuration {
            guest_session: Some(Uuid::new_v4()),
            ..Default::default()
        };
        let mut current = old.clone();
        let observed = || Activity {
            names: ["Visitor".into()].into(),
            observed: Some(Instant::now()),
            ..Default::default()
        };
        assert!(current.publish(&old, &activity, observed()));
        current.replace(Configuration::default(), &activity);
        assert!(activity.lock().expect("active").names.is_empty());
        current.replace(
            Configuration {
                guest_session: Some(Uuid::new_v4()),
                ..Default::default()
            },
            &activity,
        );
        assert!(!current.publish(&old, &activity, observed()));
        assert!(activity.lock().expect("active").names.is_empty());
    }

    #[test]
    fn roster_rejects_unknown_and_ambiguous_names_and_recognizes_ignored_labels() {
        let members = ["Avery", "Ivory", "Drake Rivers", "Sam's Music Player"];
        assert_eq!(roster_name("XQTR", &members), "");
        assert_eq!(roster_name("Avey", &members), "");
        assert_eq!(roster_name("Avory", &members), "");
        assert_eq!(roster_name("Drake Rivrs", &members), "Drake Rivers");
        assert_eq!(
            roster_name("sam’s music player", &members),
            "Sam's Music Player"
        );
        assert_eq!(roster_name(" Avery ", &[]), "Avery");
    }

    #[test]
    fn tile_targets_its_lower_label_and_solid_online_dots_are_skipped() {
        let mut frame = vec![0; WIDTH * HEIGHT * 3];
        let mut paint = |x: usize, y: usize| {
            let offset = (y * WIDTH + x) * 3;
            frame[offset..offset + 3].copy_from_slice(&[65, 165, 95]);
        };
        for y in 0..120 {
            for x in 0..200 {
                if !(3..197).contains(&x) || !(3..117).contains(&y) {
                    paint(50 + x, 75 + y);
                }
            }
        }
        for y in 0..22 {
            for x in 0..22 {
                if (x as i32 - 11).pow(2) + (y as i32 - 11).pow(2) <= 100 {
                    paint(300 + x, 300 + y);
                }
            }
        }
        let boxes = indicators(&frame);
        assert_eq!(boxes.len(), 1);
        let label = boxes[0];
        assert!(label.x >= 50 && label.x + label.w <= 250);
        assert!(label.y > 135 && label.y + label.h <= 195);
    }

    #[test]
    fn green_avatar_ring_targets_the_name_on_its_right() {
        let mut rgb = vec![0; WIDTH * HEIGHT * 3];
        let (center_x, center_y) = (101, 218);
        for y in center_y - 24..=center_y + 24 {
            for x in center_x - 24..=center_x + 24 {
                let radius =
                    (x as i32 - center_x as i32).pow(2) + (y as i32 - center_y as i32).pow(2);
                if (19 * 19..=23 * 23).contains(&radius) {
                    rgb[(y * WIDTH + x) * 3..(y * WIDTH + x) * 3 + 3]
                        .copy_from_slice(&[65, 165, 95]);
                }
            }
        }
        let boxes = indicators(&rgb);
        assert_eq!(boxes.len(), 1);
        assert!(boxes[0].x > center_x + 23);
        assert_eq!(
            normalized("Sam’s Music Player"),
            normalized("sam's music player")
        );
        assert!(differs_by_one("cameronbrookfield", "cameronbrookfiel"));
    }
}
