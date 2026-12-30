use super::*;
use crate::i18n::tr_format;
use quill_core::spatial::{MIN_SEAT_DISTANCE, SetupIssue, placement::MIN_DEGREES};

impl Editor {
    pub(super) fn input_issue(
        &self,
        devices: Option<&media::Devices>,
        failed: bool,
    ) -> Option<&'static str> {
        if self.layout.device.is_empty() {
            return Some(tr("Select the six-channel 16 kHz USB array."));
        }
        if failed || devices.is_some_and(|d| !d.inputs.contains_key(&self.layout.device)) {
            return Some(tr("Reconnect the array or choose an available microphone."));
        }
        if devices
            .and_then(|d| d.formats.get(&self.layout.device))
            .is_some_and(|f| f.incompatible_array())
        {
            return Some(tr("Select the six-channel 16 kHz USB array."));
        }
        devices.is_none().then(|| tr("Checking microphone inputs…"))
    }

    pub(super) fn input_status(&self, view: &Desktop) -> Div {
        let format = view
            .devices
            .as_ref()
            .filter(|_| view.device_error.is_none())
            .and_then(|d| d.formats.get(&self.layout.device));
        let mut row = div().flex().flex_wrap().items_center().gap_2();
        if let Some(f) = format {
            let number = |n: u32| {
                if n == 0 {
                    "—".to_owned()
                } else {
                    n.to_string()
                }
            };
            let channels = number(f.channels);
            let rate = number(f.rate);
            row = row.child(label(tr_format!(
                "Input channels {channels} · {rate} Hz",
                [channels, rate]
            )));
        }
        row.child(
            label(tr("Requires 6 channels at 16 kHz, raw microphones on 3–6.")).whitespace_normal(),
        )
        .child(
            button("array-guide", tr("Firmware and routing")).on_click(|_, _, cx| {
                cx.open_url("https://vechs.github.io/power-word-quill/guide/table/")
            }),
        )
    }

    pub(super) fn setup_issue(&self, view: &Desktop) -> Option<String> {
        if let Some(issue) = self.input_issue(view.devices.as_ref(), view.device_error.is_some()) {
            return Some(issue.to_owned());
        }
        let campaign = view.current_campaign()?;
        if campaign.channel_members.is_empty() {
            return Some(tr("Add speakers in Campaign Settings.").to_owned());
        }
        let issue = self
            .layout
            .setup_issue(&self.layout.device, &campaign.channel_members)?;
        Some(self.guidance(issue))
    }

    fn guidance(&self, issue: SetupIssue) -> String {
        match issue {
            SetupIssue::Device => tr("Select the six-channel 16 kHz USB array.").to_owned(),
            SetupIssue::NoSeats => tr("Add seat").to_owned(),
            SetupIssue::Speaker(i) => tr_format!("Assign a speaker to seat {}.", [], i + 1),
            SetupIssue::Near(i) => {
                let seat = i + 1;
                let distance = self.units.distance(MIN_SEAT_DISTANCE);
                let unit = self.units.symbol();
                tr_format!(
                    "Place seat {seat} at least {distance} {unit} from the microphone.",
                    [seat, distance, unit]
                )
            }
            SetupIssue::Duplicate(i, j) => {
                let (a, b) = (i + 1, j + 1);
                tr_format!("Assign different speakers to seats {a} and {b}.", [a, b])
            }
            SetupIssue::Angle(i, j) => {
                let (a, b, angle) = (i + 1, j + 1, MIN_DEGREES);
                tr_format!(
                    "Separate seats {a} and {b} by at least {angle}° as seen from the microphone.",
                    [a, b, angle]
                )
            }
            SetupIssue::Calibration(i) => tr_format!("Calibrate seat {}.", [], i + 1),
            SetupIssue::Similar(i, j) => {
                let (a, b) = (i + 1, j + 1);
                tr_format!(
                    "Seats {a} and {b} sound too close. Recalibrate separately or move a seat.",
                    [a, b]
                )
            }
        }
    }

    pub(super) fn setup_status(&self, view: &Desktop) -> Div {
        let done = self
            .layout
            .seats
            .iter()
            .filter(|s| s.calibration.is_some())
            .count();
        let total = self.layout.seats.len();
        let progress = tr_format!("Calibrated {done}/{total}", [done, total]);
        let next = self
            .setup_issue(view)
            .unwrap_or_else(|| tr("Ready to transcribe").to_owned());
        label(format!("{progress} · {next}")).whitespace_normal()
    }
}
