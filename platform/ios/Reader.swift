import UIKit

@main
final class ReaderApp: UIResponder, UIApplicationDelegate {
    func application(_ application: UIApplication, configurationForConnecting session: UISceneSession,
                     options: UIScene.ConnectionOptions) -> UISceneConfiguration {
        let config = UISceneConfiguration(name: nil, sessionRole: session.role)
        config.delegateClass = ReaderScene.self
        return config
    }
}

final class ReaderScene: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?
    // GPUI owns a single application and window for the lifetime of the process.
    private static let reader = ReaderHost()

    func scene(_ scene: UIScene, willConnectTo session: UISceneSession,
               options connectionOptions: UIScene.ConnectionOptions) {
        guard let scene = scene as? UIWindowScene else { return }
        let window = UIWindow(windowScene: scene)
        window.rootViewController = UINavigationController(rootViewController: Self.reader)
        self.window = window
        window.makeKeyAndVisible()
    }

    func sceneDidBecomeActive(_ scene: UIScene) {
        gpui_ios_did_become_active(nil)
        Self.reader.resume()
    }

    func sceneWillResignActive(_ scene: UIScene) {
        Self.reader.suspend()
        gpui_ios_will_resign_active(nil)
    }
}

final class ReaderHost: UIViewController {
    private var handle: UnsafeMutableRawPointer?
    private var surface: UIViewController?
    private var display: CADisplayLink?
    private weak var login: UIAlertController?

    override func viewDidLoad() {
        super.viewDidLoad()
        title = "Power Word Quill"
        view.backgroundColor = .systemBackground
        gpui_ios_set_embedded()
        pwq_ios_register()
        gpui_ios_run_demo()
        guard let handle = gpui_ios_get_window(), let raw = gpui_ios_view_controller(handle) else {
            title = "Reader unavailable"
            return
        }
        self.handle = handle
        let controller = Unmanaged<UIViewController>.fromOpaque(raw).takeUnretainedValue()
        surface = controller
        addChild(controller)
        view.addSubview(controller.view)
        controller.didMove(toParent: self)
        navigationItem.rightBarButtonItem = UIBarButtonItem(
            title: "Sign in", style: .plain, target: self, action: #selector(signIn))
        navigationItem.leftBarButtonItem = UIBarButtonItem(
            title: "Sign out", style: .plain, target: self, action: #selector(signOut))
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        guard let handle else { return }
        surface?.view.frame = view.safeAreaLayoutGuide.layoutFrame
        gpui_ios_layout_view(handle)
    }

    func resume() {
        guard display == nil else { return }
        let link = CADisplayLink(target: self, selector: #selector(frame))
        link.add(to: .main, forMode: .common)
        display = link
    }

    func suspend() {
        display?.invalidate()
        display = nil
        login?.textFields?.forEach { $0.text = nil }
        login?.dismiss(animated: false)
        signOut()
    }

    @objc private func frame() {
        guard let handle else { return }
        _ = gpui_ios_request_frame(handle)
        surface?.view.isHidden = !pwq_ios_current_frame()
    }

    @objc private func signOut() {
        surface?.view.isHidden = true
        pwq_ios_close()
    }

    @objc private func signIn() {
        signOut()
        let sheet = UIAlertController(title: "PWQ Server",
            message: "Use a device token for this server. Switching apps signs you out.",
            preferredStyle: .alert)
        login = sheet
        sheet.addTextField {
            $0.placeholder = "https://server.example"
            $0.keyboardType = .URL
            $0.autocapitalizationType = .none
            $0.autocorrectionType = .no
        }
        sheet.addTextField {
            $0.placeholder = "Device token"
            $0.isSecureTextEntry = true
            $0.autocapitalizationType = .none
            $0.autocorrectionType = .no
        }
        sheet.addAction(UIAlertAction(title: "Cancel", style: .cancel))
        sheet.addAction(UIAlertAction(title: "Connect", style: .default) { [weak sheet, weak self] _ in
            guard let fields = sheet?.textFields, let url = fields[0].text, let token = fields[1].text,
                  !token.isEmpty, !url.utf8.contains(0), !token.utf8.contains(0),
                  self?.view.window?.windowScene?.activationState == .foregroundActive else { return }
            fields[1].text = nil
            self?.surface?.view.isHidden = true
            url.withCString { address in token.withCString { pwq_ios_connect(address, $0) } }
        })
        present(sheet, animated: true)
    }
}
