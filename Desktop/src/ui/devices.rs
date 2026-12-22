use super::*;

impl Desktop {
    pub(super) fn monitor_devices(cx: &Context<Self>) -> Task<()> {
        cx.spawn(async |this, cx| {
            loop {
                let Ok(active) = this.read_with(cx, |v, _| {
                    v.live.is_some()
                        || v.settings.input_device.is_some()
                        || v.settings.output_device.is_some()
                        || matches!(v.dialog, Some(Dialog::Settings { .. }))
                }) else {
                    break;
                };
                if active {
                    let result = cx
                        .background_executor()
                        .spawn(async { media::Devices::scan() })
                        .await;
                    if this
                        .update(cx, |v, cx| {
                            match result {
                                Ok(devices) => {
                                    if v.device_error.is_none()
                                        && v.devices.as_ref() == Some(&devices)
                                    {
                                        return;
                                    }
                                    if v.settings
                                        .output_device
                                        .as_ref()
                                        .is_some_and(|target| !devices.outputs.contains_key(target))
                                    {
                                        v.pause_playback();
                                    }
                                    if let (Some(live), Some(target), Some(previous)) =
                                        (&v.live, &v.settings.input_device, &v.devices)
                                    {
                                        if !previous.inputs.contains_key(target)
                                            && devices.inputs.contains_key(target)
                                        {
                                            // Reopen by stable node name, then require actual PCM buffers.
                                            live.control.microphone(Some(target.clone()));
                                        }
                                    }
                                    v.devices = Some(devices);
                                    v.device_error = None;
                                }
                                Err(error) => {
                                    if v.device_error.as_ref() == Some(&error) {
                                        return;
                                    }
                                    v.device_error = Some(error);
                                }
                            }
                            cx.notify();
                        })
                        .is_err()
                    {
                        break;
                    }
                }
                cx.background_executor()
                    .timer(Duration::from_secs(if active { 3 } else { 1 }))
                    .await;
            }
        })
    }

    pub(super) fn device_prompt(&self) -> Option<String> {
        if let Some(devices) = &self.devices {
            let missing = [
                (
                    self.settings.input_device.as_ref(),
                    &devices.inputs,
                    tr("Microphone"),
                ),
                (
                    self.settings.output_device.as_ref(),
                    &devices.outputs,
                    tr("Playback output"),
                ),
            ]
            .into_iter()
            .filter_map(|(target, list, kind)| {
                target
                    .filter(|target| !list.contains_key(*target))
                    .map(|_| kind)
            })
            .collect::<Vec<_>>();
            if !missing.is_empty() {
                return Some(crate::i18n::tr_format!(
                    "{} unavailable. Reconnect or select another device.",
                    [],
                    missing.join(" and ")
                ));
            }
        }
        self.mic_error.clone().or_else(|| {
            self.device_error
                .as_ref()
                .map(|e| crate::i18n::tr_format!("Cannot monitor audio devices. {e}", [e]))
        })
    }

    pub(super) fn device_picker(&self, input: bool, draft: &Settings, cx: &Context<Self>) -> Div {
        let (title, menu, selected, devices) = if input {
            (
                tr("Microphone input"),
                Menu::InputDevice,
                &draft.input_device,
                self.devices.as_ref().map(|d| &d.inputs),
            )
        } else {
            (
                tr("Playback output"),
                Menu::OutputDevice,
                &draft.output_device,
                self.devices.as_ref().map(|d| &d.outputs),
            )
        };
        let current = selected.as_ref().map_or(tr("System default"), |target| {
            devices
                .and_then(|list| list.get(target))
                .map_or(tr("Unavailable"), String::as_str)
        });
        setting_row(
            title,
            self.picker(
                menu,
                picker_button(title, current.to_owned())
                    .justify_between()
                    .w_full(),
                cx,
            ),
        )
    }
}
