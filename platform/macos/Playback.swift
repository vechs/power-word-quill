import AVFoundation

// Rust feeds mono 16 kHz PCM with bounded lookahead for live gain changes.
// Keep three 40 ms slots in flight and prime two before starting the player.
// Only the last buffer needs to wait for Bluetooth/device presentation latency.
func streamPlayback(
    read: () throws -> AVAudioPCMBuffer?,
    start: () -> Void,
    schedule: (AVAudioPCMBuffer, AVAudioPlayerNodeCompletionCallbackType, @escaping AVAudioPlayerNodeCompletionHandler) -> Void
) rethrows {
    let slots = DispatchSemaphore(value: 3)
    let drain = DispatchGroup()
    var prime = 2
    var pending = try read()
    while let buffer = pending {
        pending = try read()
        let last = pending == nil
        slots.wait()
        drain.enter()
        schedule(buffer, last ? .dataPlayedBack : .dataRendered) { _ in
            slots.signal()
            drain.leave()
        }
        if prime > 0 {
            prime -= 1
            if prime == 0 || last { start() }
        }
    }
    drain.wait()
}
