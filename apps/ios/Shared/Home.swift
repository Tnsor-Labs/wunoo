import Foundation
import UIKit

/// Where all is kept that both the app and what appears under Share need: who this is, and files on their way.
enum Home {
    /// Whoever builds it with another account has another name for it, see App.xcconfig. Without one, each has
    /// its own place, and nothing can be shared to Wunoo.
    static let shared = (Bundle.main.object(forInfoDictionaryKey: "WunooGroup") as? String)
        .flatMap { FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: $0) }

    private static func place(_ name: String) -> URL {
        var at = (shared ?? .applicationSupportDirectory).appendingPathComponent(name, isDirectory: true)
        try? FileManager.default.createDirectory(at: at, withIntermediateDirectories: true)
        // Who this is belongs to this device alone, and not to one that is set up from its backup.
        var alone = URLResourceValues()
        alone.isExcludedFromBackup = true
        try? at.setResourceValues(alone)
        return at
    }

    static var node: URL { place("node") }
    static var outbox: URL { place("outbox") }
    /// What arrives is here until all of it is there.
    static var arrives: URL { place("arrives") }
    /// What the user has set, for both.
    static let settings = shared == nil ? UserDefaults.standard : UserDefaults(suiteName: Bundle.main.object(forInfoDictionaryKey: "WunooGroup") as? String) ?? .standard

    @MainActor static var name: String {
        let n = settings.string(forKey: "name") ?? ""
        return n.isEmpty ? UIDevice.current.name : n
    }

    /// Starts the core as this device. Not on the main thread.
    static func start(_ name: String, _ kind: DeviceKind, _ os: String, port: UInt16, along: Bool = false, _ sink: EventSink) throws -> Node {
        let n = try Node.start(cfg: NodeConfig(
            dataDir: node.path, downloadDir: arrives.path, name: name, kind: kind, os: os, port: port,
            discovery: false, onBattery: true, camera: false, microphone: false, along: along
        ), sink: sink)
        n.setAway(on: settings.bool(forKey: "fromAnywhere"))
        return n
    }
}

/// This device can only be there once. Whoever holds it is it: the app, or what appears under Share.
final class Holder: @unchecked Sendable {
    /// Said by whoever wants to have it.
    private static let please = "app.wunoo.please" as CFString
    private let file: Int32 = open(Home.node.appendingPathComponent("turn").path, O_CREAT | O_RDWR | O_CLOEXEC, 0o600)

    /// Asks for it, and waits for it. Not on the main thread.
    func take(patience: TimeInterval) -> Bool {
        let end = Date().addingTimeInterval(patience)
        while flock(file, LOCK_EX | LOCK_NB) != 0 {
            guard file >= 0, Date() < end else { return false }
            CFNotificationCenterPostNotification(CFNotificationCenterGetDarwinNotifyCenter(), CFNotificationName(Self.please), nil, nil, true)
            Thread.sleep(forTimeInterval: 0.1)
        }
        return true
    }

    func give() { flock(file, LOCK_UN) }

    /// Another one asks for it. There is only one that does something then.
    private static var asked: (() -> Void)?

    static func onAsked(_ f: @escaping () -> Void) {
        let first = asked == nil
        asked = f
        guard first else { return }
        CFNotificationCenterAddObserver(CFNotificationCenterGetDarwinNotifyCenter(), nil, { _, _, _, _, _ in
            DispatchQueue.main.async { Holder.asked?() }
        }, please, nil, .deliverImmediately)
    }

    deinit { close(file) }
}

/// Files on their way out. What another app lends can be gone a moment later, so there is a copy, which
/// takes no room where both are on the same disk. It stays until the other device has it all, even if the
/// app is ended before.
enum Outbox {
    private static let key = "outbox"

    static func take(_ file: URL) throws -> URL {
        let lent = file.startAccessingSecurityScopedResource()
        defer { if lent { file.stopAccessingSecurityScopedResource() } }
        let to = try place(file.lastPathComponent)
        try FileManager.default.copyItem(at: file, to: to)
        return to
    }

    /// Something that is no file yet.
    static func take(_ d: Data, _ name: String) throws -> URL {
        let to = try place(name)
        try d.write(to: to)
        return to
    }

    private static func place(_ name: String) throws -> URL {
        let dir = Home.outbox.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir.appendingPathComponent(name)
    }

    static func sources(_ files: [URL]) -> [FileSource] {
        files.map { FileSource(name: $0.lastPathComponent, size: UInt64((try? $0.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0), path: $0.path, fd: nil) }
    }

    static func belongs(_ files: [URL], to transfer: String) {
        var all = Home.settings.dictionary(forKey: key) as? [String: [String]] ?? [:]
        all[transfer] = files.map { $0.deletingLastPathComponent().lastPathComponent }
        Home.settings.set(all, forKey: key)
    }

    static func over(_ transfer: String) {
        guard var all = Home.settings.dictionary(forKey: key) as? [String: [String]], let dirs = all.removeValue(forKey: transfer) else { return }
        Home.settings.set(all, forKey: key)
        // Only what is ours: a name, and no way out of the folder.
        for d in dirs where UUID(uuidString: d) != nil { try? FileManager.default.removeItem(at: Home.outbox.appendingPathComponent(d)) }
    }
}
