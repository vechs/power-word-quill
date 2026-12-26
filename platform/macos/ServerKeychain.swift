import Foundation
import LocalAuthentication
import Security

// Match GPUI's existing Internet Password record. Keep the non-interactive
// policy on this query only. The ordinary GPUI path handles explicit Recheck.
@_cdecl("pwq_silent_server_token")
public func silentServerToken(_ name: UnsafePointer<CChar>, _ output: UnsafeMutablePointer<UInt8>, _ capacity: Int) -> Bool {
    guard capacity == 64, let server = String(validatingCString: name),
          server.hasPrefix("powerwordquill://server/") else { return false }
    let context = LAContext()
    context.interactionNotAllowed = true
    defer { context.invalidate() }
    let query: [CFString: Any] = [
        kSecClass: kSecClassInternetPassword,
        kSecAttrServer: server,
        kSecAttrAccount: "PWQ Server",
        kSecUseAuthenticationContext: context,
        kSecMatchLimit: kSecMatchLimitOne,
        kSecReturnData: true
    ]
    var result: CFTypeRef?
    guard SecItemCopyMatching(query as CFDictionary, &result) == errSecSuccess,
          let bytes = result as? Data, bytes.count == capacity else { return false }
    bytes.copyBytes(to: output, count: capacity)
    return true
}
