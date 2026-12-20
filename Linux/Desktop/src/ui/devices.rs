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
                    "Microphone",
                ),
                (
                    self.settings.output_device.as_ref(),
                    &devices.outputs,
                    "Playback output",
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
                return Some(format!(
                    "{} unavailable. Reconnect or select another device.",
                    missing.join(" and ")
                ));
            }
        }
        self.mic_error.clone().or_else(|| {
            self.device_error
                .as_ref()
                .map(|e| format!("Cannot monitor PipeWire devices. {e}"))
        })
    }

    pub(super) fn device_picker(&self, input: bool, draft: &Settings, cx: &Context<Self>) -> Div {
        let (title, menu, selected, devices) = if input {
            (
                "Microphone input",
                Menu::InputDevice,
                &draft.input_device,
                self.devices.as_ref().map(|d| &d.inputs),
            )
        } else {
            (
                "Call Notes playback output",
                Menu::OutputDevice,
                &draft.output_device,
                self.devices.as_ref().map(|d| &d.outputs),
            )
        };
        let current = selected.as_ref().map_or("System default", |target| {
            devices
                .and_then(|list| list.get(target))
                .map_or("Unavailable", String::as_str)
        });
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(label(title))
            .child(
                button(title, format!("{current}  ⌄"))
                    .on_click(cx.listener(move |v, _, _, cx| v.toggle_menu(menu, cx))),
            )
            .when(self.menu == Some(menu), |picker| {
                let options = std::iter::once((None, "System default".to_string())).chain(
                    devices
                        .into_iter()
                        .flatten()
                        .map(|(name, label)| (Some(name.clone()), label.clone())),
                );
                picker.child(card().children(options.enumerate().map(
                    |(index, (target, title))| {
                        menu_item(SharedString::from(format!("device-{index}")), title).on_click(
                            cx.listener(move |v, _, _, cx| {
                                if let Some(Dialog::Settings { draft, .. }) = &mut v.dialog {
                                    if input {
                                        draft.input_device = target.clone()
                                    } else {
                                        draft.output_device = target.clone()
                                    }
                                }
                                v.menu = None;
                                cx.notify()
                            }),
                        )
                    },
                )))
            })
    }
}
