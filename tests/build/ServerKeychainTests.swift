import Foundation
import LocalAuthentication
import Security

// Inject test data at the Security framework boundary. Never read, create or
// unlock a Keychain item on the developer's Mac or on a hosted runner.
@main
enum ServerKeychainTests {
    static func main() {
        let prefix = "powerwordquill://server/"
        let digest = String(repeating: "a0", count: 32)
        let key = prefix + digest
        let token = Data(repeating: 0x61, count: 64)
        for invalid in ["", prefix, prefix + "unknown", "call-notes://ai/example", key + "0"] {
            let result = readServerToken(invalid) { _ in
                fatalError("Query outside the server namespace")
            }
            precondition(result == nil)
        }
        if CommandLine.arguments.contains("--expect-restricted-context") {
            let result = readServerToken(key) { _ in
                fatalError("A restricted authentication context reached the Keychain")
            }
            precondition(result == nil)
            print("Unavailable LocalAuthentication policy prevented the lookup.")
            return
        }
        for status in [errSecSuccess, errSecInteractionNotAllowed, errSecUserCanceled,
                       errSecItemNotFound, errSecAuthFailed, errSecNotAvailable] {
            var calls = 0
            let result = readServerToken(key) { query in
                calls += 1
                precondition(query[kSecClass] as? String == kSecClassInternetPassword as String)
                precondition(query[kSecAttrServer] as? String == key)
                precondition(query[kSecAttrAccount] as? String == "PWQ Server")
                precondition(query[kSecMatchLimit] as? String == kSecMatchLimitOne as String)
                precondition(query[kSecReturnData] as? Bool == true)
                let context = query[kSecUseAuthenticationContext] as? LAContext
                precondition(context?.interactionNotAllowed == true)
                return (status, token as CFData)
            }
            precondition(calls == 1 && result == (status == errSecSuccess ? token : nil))
        }
        for bytes in [Data(), token.dropLast(), token + Data([0])] {
            precondition(readServerToken(key) { _ in (errSecSuccess, bytes as CFData) } == nil)
        }
        print("Server credential lookup requested no interaction and failed closed without retry.")
    }
}
