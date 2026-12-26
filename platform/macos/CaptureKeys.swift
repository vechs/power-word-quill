// Register only the user-selected combinations. No keyboard monitor or
// accessibility permission is needed. All entry points run on GPUI's main thread.
import Carbon

private let signature: OSType = 0x5057514B
@MainActor private var registrations = [EventHotKeyRef]()
@MainActor private var handler: EventHandlerRef?
@MainActor private var queued = [UInt32]()
@MainActor private var held = Set<UInt32>()

@MainActor @_cdecl("pwq_register_key")
public func registerCaptureKey(_ id: UInt32, _ letter: UInt8) -> Bool {
    let keys: [Int] = [
        kVK_ANSI_A, kVK_ANSI_B, kVK_ANSI_C, kVK_ANSI_D, kVK_ANSI_E, kVK_ANSI_F,
        kVK_ANSI_G, kVK_ANSI_H, kVK_ANSI_I, kVK_ANSI_J, kVK_ANSI_K, kVK_ANSI_L,
        kVK_ANSI_M, kVK_ANSI_N, kVK_ANSI_O, kVK_ANSI_P, kVK_ANSI_Q, kVK_ANSI_R,
        kVK_ANSI_S, kVK_ANSI_T, kVK_ANSI_U, kVK_ANSI_V, kVK_ANSI_W, kVK_ANSI_X,
        kVK_ANSI_Y, kVK_ANSI_Z
    ]
    guard letter < keys.count else { return false }
    if handler == nil {
        var types = [kEventHotKeyPressed, kEventHotKeyReleased].map {
            EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32($0))
        }
        let status = InstallEventHandler(GetApplicationEventTarget(), { _, event, _ in
            guard let event else { return OSStatus(eventNotHandledErr) }
            var key = EventHotKeyID()
            guard GetEventParameter(event, EventParamName(kEventParamDirectObject),
                                    EventParamType(typeEventHotKeyID), nil,
                                    MemoryLayout<EventHotKeyID>.size, nil, &key) == noErr,
                  key.signature == signature else { return OSStatus(eventNotHandledErr) }
            let released = GetEventKind(event) == UInt32(kEventHotKeyReleased)
            let action = key.id
            MainActor.assumeIsolated {
                if released { held.remove(action) }
                else if held.insert(action).inserted && queued.count < 64 { queued.append(action) }
            }
            return noErr
        }, 2, &types, nil, &handler)
        guard status == noErr else { return false }
    }
    var ref: EventHotKeyRef?
    let err = RegisterEventHotKey(UInt32(keys[Int(letter)]), UInt32(controlKey | shiftKey),
                                  EventHotKeyID(signature: signature, id: id),
                                  GetApplicationEventTarget(), 0, &ref)
    guard err == noErr, let ref else { return false }
    registrations.append(ref)
    return true
}

@MainActor @_cdecl("pwq_next_key")
public func nextCaptureKey() -> UInt32 {
    queued.isEmpty ? 0 : queued.removeFirst()
}

@MainActor @_cdecl("pwq_release_keys")
public func releaseCaptureKeys() {
    for ref in registrations { UnregisterEventHotKey(ref) }
    registrations.removeAll()
    if let handler { RemoveEventHandler(handler) }
    handler = nil
    queued.removeAll()
    held.removeAll()
}
