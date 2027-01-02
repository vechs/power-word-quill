# Record around a table

**Experimental.** Check your array firmware and channel routing before seating players. The heatmap compares geometry. It cannot predict room echoes or identify people from voiceprints.

This mode uses a single four-microphone array without Discord or screen sharing. Tell everyone before the sound checks and recording. Add the players as channel members of the active campaign.

The reSpeaker XVF3800 with XIAO ESP32-S3 [ships in I²S mode](https://wiki.seeedstudio.com/respeaker_xvf3800_xiao_getting_started/). Connect the array’s USB port to the computer with **six-channel 16 kHz USB firmware** and [route channels 3–6 to raw microphones 0–3](https://github.com/respeaker/reSpeaker_XVF3800_USB_4MIC_ARRAY/blob/master/python_control/readme.md). Check that the OS exposes six discrete channels. On Linux use a multichannel PipeWire source without remixing. On Windows use a six-channel 16 kHz shared-mode endpoint. PWQ does not flash firmware, configure the array or receive wireless audio.

**Capture ▾ → In-person table** shows the selected input’s channel count and rate when the host reports them. A dash marks missing information. A stereo input cannot supply the four independent microphone signals. Check the firmware for your exact board and reconnect the USB cable. On Linux, PipeWire can convert the rate. A six-channel descriptor alone cannot confirm the wiring. Use **Calibrate** to check the raw channels.

### Wireless feasibility

Wi-Fi and Bluetooth capture are unsupported. The [XIAO ESP32-S3 bridge example](https://wiki.seeedstudio.com/respeaker_xvf3800_i2s_usb_bridge/) carries stereo. PWQ requires four separate raw channels on one sample clock. [ESP32-S3 I²S controllers support time-division multiplexing](https://docs.espressif.com/projects/esp-idf/en/stable/esp32s3/api-reference/peripherals/i2s.html), but the required four-channel path through the XVF3800 firmware and board wiring is unverified. Keep using six-channel USB for experiments.

Any future prototype should carry audio over Wi-Fi and reserve Bluetooth Low Energy for optional setup and control. Both share [one 2.4 GHz radio](https://docs.espressif.com/projects/esp-idf/en/stable/esp32s3/api-guides/coexist.html). See the [offline bandwidth and timing check](../development/testing.md#estimate-wireless-table-transport) for the assumptions and outstanding measurements. The placement tool needs only the existing table geometry.

## Plan the layout

[![In-person table editor before adding seats, with the microphone at the centre](../images/in-person.png)](../images/in-person.png)

1. Open **Capture ▾ → In-person table** while screen sharing is off. Use the microphone dropdown at the top to choose the array. A new layout starts with your preferred input. Saving the layout remembers the array for this campaign and leaves **Settings → Audio** unchanged. Choose a shape or click **Draw** and mark the corners in order. The default rectangle represents a 340 × 170 cm tabletop inside a 600 × 300 cm room.
2. Choose **Edit dimensions** to enter table width and depth, room width and depth, and grid spacing (initially 50 cm). **Settings → General → Localization → Measurement units** defaults to metric. Hover over the label for its in-person use. Imperial accepts inches or feet and inches such as `8' 6"`. **Apply dimensions** rescales the outline and refreshes the heatmap. The room grows to fit a larger table if you leave its size unchanged. Existing seats, the microphone and obstacles keep their distances from each other.
3. Use **+** and **−** to zoom. Select **Pan** and drag the grid even at 100%. **Reset Zoom** recentres the room at 100%. **Snap to grid** shows the grid and previews the nearest intersection when placing an item. Apply changes in **Edit dimensions** to use the new grid for future placements and moves. Existing positions stay put. To mark a laptop, GM screen or other obstacle, choose **Exclude area** and drag a rectangle or select opposite corners. **Undo area** removes the last one.
4. **Optimise Placements** suggests a seat for every campaign member and moves **M**, the microphone, to a clear spot. It tries several seating arrangements around the outline, keeping seat centres at least 55 cm apart and directions at least 12° apart. Use **Undo** and **Redo** while editing to step through layout changes, including automatic placement, drawing and calibration. If no arrangement fits, the draft stays unchanged. You can also use **Add seat**, assign names by number and **Move** individual seats. With the map focused, use arrows to move, Shift+arrows for fine adjustments when snapping is off, and Enter to place.
5. With at least two seats, **Heatmap** compares microphone positions across the tabletop, normally every 10 cm. Green is better, red is worse. The ring marks the best clear position found, measured from the upper left of the room. The estimate favours distinct directions, balanced distances and a shorter distance to the farthest player. It cannot predict echoes or acoustic shadows. Choose **Use best position** after manual changes, or **Move mic** to match the real array. **Save layout** keeps the campaign plan without starting a session.
6. Arrange the physical seats and array to match the plan. Use **Calibrate** to have each person speak alone from their seat for three seconds. Recalibrate after moving seats, moving or rotating the array, or changing channel routing. **Start transcript** saves the plan and starts local capture. Changing input devices requires stopping the session.

Below the map, check **Calibrated** for progress and the next step. The numbers refer to seats on the map. Assign one current speaker per seat. Leave at least 10 cm between each seat and the microphone, and at least 12° between directions. If measured directions still sound too close, check that each person spoke alone from the correct seat. Try a wider angle and recalibrate. You can save an incomplete plan. Reconnect a missing array or choose another input before calibrating or starting.

## Check the microphone channels

Click **Calibrate** on one seat and speak steadily from that position. Progress counts audio received from the array. Click **Cancel** to discard the check. Cancellation or an interrupted connection leaves the previous calibration in place. A complete check that cannot establish a direction clears that seat’s calibration. **Undo** restores the previous one.

The latest check shows **USB peaks (dBFS)** below the seat. Each number from 3 through 6 identifies a raw USB channel. Levels closer to 0 are louder. A warning means at least one sample reached the clipping threshold. Lower the input level and retry. If a channel reads −∞ it received digital silence. If all four inputs are identical, check the firmware mode and disable input remixing. Matching peak readings alone need not indicate duplicated audio.

A successful check also shows the typical level of your voice in dBFS. A quiet-seat warning means the base gain alone cannot reach the target. Speak normally and use **Verify**. If you move the array, recalibrate everyone.

During recording, PWQ uses each seat’s calibration to raise quieter voices by up to about 12 dB when the direction is clear. Gain fades over at most 160 ms if the direction becomes uncertain. Silence, overlapping voices and pauses clear the extra gain. A soft limiter protects loud syllables on the boosted signal. Raw input meters and the overlap recording keep their original scale. Raising the level can also raise room noise.

If the direction changed between the two halves, sit still and have others stay quiet for all three seconds. For an unclear direction, check for echoes or obstructions, then adjust the seat or array and recalibrate. The result is temporary. Another check, plan edit or closing the editor clears the feedback.

## Verify the seats before recording

After all seats are calibrated and the setup checks pass, choose **Verify · 3 s** on a seat and ask just that person to speak. This optional test uses three seconds of new input and the same directional steering as live capture. It never starts a session, runs Whisper, saves audio or changes the plan.

The first time shown below the row is the duration attributed solely to the intended seat. Other seat numbers show where the sound was attributed instead. **Quiet** is below the steering gate. **Unidentified speaker** means the signal was above the gate without a confident direction. **Overlap** counts two directions together and does not count towards either solo time. All times are measured in 20 ms steps. They measure where sound came from, without identifying who spoke.

Verify each seat to compare the rows. If a different seat consistently wins, check the names, positions and array orientation, then recalibrate. If several seats give poor results, check room noise and reflections. A successful check in a quiet room cannot guarantee accurate attribution during conversation. Each row keeps its latest completed result until a plan change, recalibration, device loss or closing the editor.

## Check the array while recording

Open **Sound Check** in the status bar during table capture. **Microphone** shows the mono signal after steering. **Raw array inputs before steering** shows the four raw USB channels independently. Compare levels while someone speaks. If only one channel stays at −∞ dBFS, check its routing. If a channel reaches full scale, check the input gain. **Reset peaks** clears the held values after a change.

The raw meters use the active stream and keep only peak values in memory while the panel is open. The meters leave the original recording and overlap data unchanged. Stop capture before changing devices or recalibrating.

## What calibration saves

Calibration keeps relative arrival times and signal level. It discards the sound-check audio and does not train on voices. The live beam follows confident directions. Unknown voices may appear as **Microphone**. Two simultaneous directions can trigger a recording health marker and a Review Queue entry. For a missed or misattributed voice, assign the intended speaker to the entry and run **Rewhisper**. It attenuates the other direction only for detected overlap. The original playback audio stays intact. Similar directions, three or more voices and reverberation can defeat separation.

The private session file `recording.spatial` holds seat names, delays and four-channel audio for detected overlap only (about 7.7 MB per minute of overlap). It and the device-local `room-layout.json` stay out of ZIPs. Imported and audio-merged sessions use normal microphone playback and Rewhisper. Text-only merges can still use the original recording’s directional data while it is retained.

See the [array test procedure](../development/testing.md#evaluate-table-capture) for synthetic results and pending physical checks.

See [Rewhisper](review.md) for recovering overlapping speech and [storage](../reference/storage.md) for the recording layout.
