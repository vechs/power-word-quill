import Foundation
import LocalAuthentication
import Security

// Match GPUI's existing Internet Password record. Keep the non-interactive
// policy on this query only. The ordinary GPUI path handles explicit Recheck.
func readServerToken(
    _ server: String,
    lookup: ([CFString: Any]) -> (OSStatus, CFTypeRef?)
) -> Data? {
    let prefix = "powerwordquill://server/"
    let digest = server.dropFirst(prefix.count)
    guard server.hasPrefix(prefix), digest.utf8.count == 64,
          digest.allSatisfy({ $0.isASCII && $0.isHexDigit }) else { return nil }

    let context = LAContext()
    context.interactionNotAllowed = true
    defer { context.invalidate() }
    // A restricted process may fail to set this policy. Do not make even
    // the first query if LocalAuthentication cannot confirm it.
    guard context.interactionNotAllowed else { return nil }
    let (status, result) = lookup([
        kSecClass: kSecClassInternetPassword,
        kSecAttrServer: server,
        kSecAttrAccount: "PWQ Server",
        kSecUseAuthenticationContext: context,
        kSecMatchLimit: kSecMatchLimitOne,
        kSecReturnData: true
    ])
    guard status == errSecSuccess, let bytes = result as? Data, bytes.count == 64 else { return nil }
    return bytes
}

@_cdecl("pwq_silent_server_token")
public func silentServerToken(
    _ name: UnsafePointer<CChar>, _ output: UnsafeMutablePointer<UInt8>, _ capacity: Int
) -> Bool {
    guard capacity == 64, let server = String(validatingCString: name) else { return false }
    let bytes = readServerToken(server) { query in
        var result: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &result)
        return (status, result)
    }
    guard let bytes else { return false }
    bytes.copyBytes(to: output, count: capacity)
    return true
}
