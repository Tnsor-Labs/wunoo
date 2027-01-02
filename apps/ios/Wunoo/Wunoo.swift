import SwiftUI
import UserNotifications

/// All that this app knows of the other devices, and all it does with them.
@MainActor final class Wunoo: ObservableObject {
    static let shared = Wunoo()

    /// What plays on another device, and when it said so.
    struct Remote {
        let players: [Player]
        let at: Date
        var first: Player? { players.first { $0.playing } ?? players.first }
    }

    struct Code: Equatable {
        let peer, name, code: String
        var waits = false
    }

    /// Something to open here that waits for a tap.
    struct Arrival: Identifiable {
        let from: String
        let item: Handoff
        var id: String { item.id }
    }

    /// Text that comes and goes by itself.
    struct Toast: Equatable {
        let id = UUID()
        let text: String
    }

    /// On another phone.
    struct Call: Equatable {
        let who, app: String
        let rings: Bool
        let photo: Data?
    }

    /// A folder of another device, as far as it has answered.
    struct Folder: Equatable {
        let on, path, find: String
        var entries: [Entry]?
        var more = false
        var problem: String?
        var previews: [String: Data?] = [:]

        /// Where that is on the device. What was found says it from the folder in which it was looked for.
        func full(_ e: Entry) -> String { path.isEmpty ? e.name : path + "/" + e.name }
    }

    @Published private(set) var peers: [Peer] = []
    @Published private(set) var known = false
    @Published private(set) var there: [String: Remote] = [:]
    @Published private(set) var volumes: [String: Int] = [:]
    @Published private(set) var abilities: [String: [Ability]] = [:]
    @Published private(set) var calls: [String: Call] = [:]
    @Published private(set) var transfers: [TransferUpdate] = []
    @Published private(set) var folder: Folder?
    /// The latest ones of each phone that lets others see them.
    @Published private(set) var photos: [String: [Photo]] = [:]
    @Published private(set) var ringing: String?
    @Published private(set) var pairing = false
    @Published var code: Code?
    @Published var pairError: String?
    @Published var toast: Toast?
    @Published var arrival: Arrival?
    /// The screen of another device that is looked at now.
    @Published var seen: Sight?
    /// This one plays what another one does.
    @Published private(set) var along: Along?
    /// Another device wants to show its screen here.
    @Published var offered: Sight.Request?

    @AppStorage("name", store: Home.settings) private var kept = ""
    @AppStorage("clipboard") var takesClipboard = true
    @AppStorage("files") var showsFiles = false
    /// Cards take the colour of the cover, not of where it plays.
    @AppStorage("coverColours") var coverColours = true
    /// The latest photos of other phones stand on the first page, if there is room.
    @AppStorage("photosFirst") var photosFirst = true
    /// Goes on through the internet where the other devices are not near, if one of them has a way in.
    @AppStorage("fromAnywhere", store: Home.settings) var fromAnywhere = false { didSet { node?.setAway(on: fromAnywhere) } }
    @AppStorage("computer") private var chosen = ""

    let news = News()

    var paired: [Peer] { peers.filter { $0.status != .nearby } }
    var online: [Peer] { peers.filter { $0.status == .connected } }
    var nearby: [Peer] { peers.filter { $0.status == .nearby } }
    var computers: [Peer] { paired.filter { $0.kind == .laptop || $0.kind == .desktop } }
    /// The one that the touchpad moves.
    var computer: Peer? { computers.first { $0.id == chosen } ?? computers.first { $0.isOnline } ?? computers.first }
    var name: String { kept.isEmpty ? UIDevice.current.name : kept }

    func nameOf(_ peer: String) -> String { peers.first { $0.id == peer }?.name ?? say("the other device") }
    func choose(_ computer: Peer) { chosen = computer.id }

    // Being there

    private(set) var node: Node?
    private var starts = false
    private var near: Nearby?
    /// What somebody has in the hand, to drop it on another device.
    var held: (from: String, player: Player)?
    /// What was asked for to be given on to another device, by the device that has it.
    private var passing: [String: (to: String, at: Date)] = [:]
    /// And what was given on, until that one says whether it plays.
    private var passed: [String: (from: String, to: String, title: String)] = [:]
    private var rest: UIBackgroundTaskIdentifier = .invalid
    private let ringer = Ringer()
    /// Off the main thread, one after the other.
    private let work = DispatchQueue(label: "wunoo.work", qos: .userInitiated)

    /// So that only one of both is this device: the app, or what appears under Share.
    private let turn = Holder()
    /// It is what the app Files shows as Wunoo.
    nonisolated static let downloads = URL.documentsDirectory

    /// The app is seen again. The core has ended if iOS let the app sleep for a while: it takes away what
    /// such an app has open, and that would not be noticed at once.
    func wake() {
        if rest != .invalid {
            UIApplication.shared.endBackgroundTask(rest)
            rest = .invalid
        }
        #if DEBUG
        if Self.pretends { return pretend() }
        #endif
        if node != nil { return tellBattery() }
        guard !starts else { return }
        starts = true
        UIDevice.current.isBatteryMonitoringEnabled = true
        enableLogging(debug: ProcessInfo.processInfo.environment["WUNOO_LOG"] != nil)
        let kind = isPad ? DeviceKind.tablet : .phone
        let os = "\(UIDevice.current.systemName) \(UIDevice.current.systemVersion)"
        let name = self.name
        let port = UInt16(ProcessInfo.processInfo.environment["WUNOO_PORT"] ?? "") ?? 0
        let (turn, sink) = (turn, Sink())
        work.async {
            // What is open under Share is this device now, and ends as soon as it is asked to.
            _ = turn.take(patience: 5)
            let started = Result { try Home.start(name, kind, os, port: port, along: true, sink) }
            DispatchQueue.main.async { MainActor.assumeIsolated { self.begun(started) } }
        }
    }

    private func begun(_ r: Result<Node, Error>) {
        starts = false
        known = true
        switch r {
        case .failure(let e): say(toast: say("Wunoo could not start: {}", words(of: e)))
        case .success(let n):
            node = n
            peers = n.peers()
            look()
            publish()
            Holder.onAsked { [weak self] in
                if UIApplication.shared.applicationState != .active { self?.leave() }
            }
            #if DEBUG
            if let link = ProcessInfo.processInfo.environment["WUNOO_LINK"] { pair(with: link) }
            #endif
            if let link = waiting { open(link) }
        }
    }

    private func look() {
        guard let node else { return }
        near?.stop()
        near = Nearby(
            id: node.id(), name: name, kind: isPad ? "tablet" : "phone", port: node.port(),
            found: { [weak self] in self?.node?.found(id: $0, name: $1, kind: $2, addrs: $3) },
            lost: { [weak self] in self?.node?.lost(label: $0) }
        )
    }

    /// The app is not seen any more. iOS gives it about half a minute, and files may need that.
    func sleep() {
        seen?.close()
        ringer.stop()
        ringing = nil
        // What is heard goes on, and as long as it does iOS lets the app be there.
        guard node != nil, along == nil, rest == .invalid else { return }
        rest = UIApplication.shared.beginBackgroundTask(withName: "goodbye") { MainActor.assumeIsolated { self.leave() } }
        if rest == .invalid { leave() }
    }

    /// Says goodbye, so that the others know at once. Files go on from where they were.
    private func leave() {
        quiet()
        near?.stop()
        near = nil
        let n = node
        node = nil
        there = [:]
        if n != nil {
            n?.shutdown()
            turn.give()
        }
        if rest != .invalid { UIApplication.shared.endBackgroundTask(rest) }
        rest = .invalid
    }

    private func playAlong(_ id: String, _ peer: String) {
        quiet()
        seen?.close()
        guard let node, let a = Along(id, peer, on: node, over: { [weak self] in if self?.along?.id == id { self?.noLongerAlong() } }) else {
            send(.screenEnd(id: id, reason: say("Something else is heard on {} now", name)), peer)
            return
        }
        withAnimation { along = a }
        send(.playsAlong(id: id), peer)
    }

    /// Whoever holds this device has heard enough, or it ended there.
    func noLongerAlong() {
        quiet()
        // It was only there for that.
        if UIApplication.shared.applicationState == .background { sleep() }
    }

    private func quiet() {
        guard let a = along else { return }
        withAnimation { along = nil }
        a.stop()
        node?.stopWatching(id: a.id)
        send(.screenEnd(id: a.id, reason: ""), a.peer)
    }

    /// Another Wi-Fi, or none.
    func networkChanged() {
        guard node != nil else { return }
        node?.networkChanged()
        look()
    }

    func tellBattery(to peer: String? = nil) {
        let d = UIDevice.current
        guard d.batteryLevel >= 0 else { return }
        let msg = Msg.battery(percent: UInt8((d.batteryLevel * 100).rounded()), charging: d.batteryState == .charging || d.batteryState == .full)
        if let peer { send(msg, peer) } else { _ = node?.broadcast(msg: msg) }
    }

    // Saying something

    @discardableResult func send(_ msg: Msg, _ to: String) -> Bool {
        #if DEBUG
        if Self.pretends, answers(msg, to) { return true }
        #endif
        return node?.send(peer: to, msg: msg) == true
    }

    /// And says so if it cannot.
    @discardableResult func trySend(_ msg: Msg, _ to: String) -> Bool {
        if send(msg, to) { return true }
        say(toast: say("{} is not reachable right now", nameOf(to)))
        return false
    }

    func say(toast text: String) {
        let t = Toast(text: text)
        withAnimation(.spring(response: 0.35, dampingFraction: 0.8)) { toast = t }
        UIAccessibility.post(notification: .announcement, argument: text)
        Task {
            try? await Task.sleep(for: .seconds(max(4, Double(text.count) / 14)))
            if toast == t { withAnimation { toast = nil } }
        }
    }

    /// Not `say` of this class, but the one for words.
    private func say(_ text: String, _ with: CustomStringConvertible...) -> String { fill(text, with) }

    func rename(_ to: String) {
        kept = to.trimmingCharacters(in: .whitespacesAndNewlines)
        node?.setName(name: name)
        look()
    }

    // Pairing

    private var waiting: URL?

    /// The code that a computer shows leads here, too, when the camera of iOS reads it.
    func open(_ link: URL) {
        guard link.scheme == "wunoo" else { return }
        guard node != nil else { return waiting = link }
        waiting = nil
        pair(with: link.absoluteString)
    }

    /// A link, or the address of the other device.
    /// For another device to scan. Whoever shows it closes it again.
    func ownLink() -> String? {
        #if DEBUG
        if Wunoo.pretends { return "wunoo://pair?made=up&n=This%20phone" }
        #endif
        return node?.createPairLink()
    }

    func closeLink() { node?.closePairLink() }

    func pair(with typed: String) {
        let typed = typed.trimmingCharacters(in: .whitespacesAndNewlines)
        pairError = nil
        do {
            if typed.hasPrefix("wunoo:") { try node?.pairWithLink(link: typed) } else { try node?.pairAddress(address: typed) }
            pairing = true
        } catch { pairError = words(of: error) }
    }

    func pair(_ p: Peer) {
        pairError = nil
        pairing = true
        node?.pair(peer: p.id)
    }

    func confirm(_ matches: Bool) {
        guard let c = code else { return }
        node?.pairConfirm(peer: c.peer, matches: matches)
        if matches { code?.waits = true } else {
            code = nil
            pairing = false
        }
    }

    func remove(_ p: Peer) { node?.unpair(peer: p.id) }

    // What plays

    func control(_ on: String, _ player: Player, _ action: MediaAction) { trySend(.mediaCommand(player: player.id, action: action), on) }
    func continueHere(_ from: String, _ player: Player) {
        passing[from] = nil
        trySend(.handoffRequest(player: player.id), from)
    }

    /// What plays on one goes on on another, and neither of them is this one. They need not know each other.
    func pass(_ from: String, _ player: Player, to: String) {
        passing[from] = (to, Date())
        if !trySend(.handoffRequest(player: player.id), from) { passing[from] = nil }
    }

    private func given(_ item: Handoff, _ peer: String) {
        guard let way = passing.removeValue(forKey: peer), Date().timeIntervalSince(way.at) < 20 else { return received(item, peer) }
        var item = item
        item.from = nameOf(peer)
        passed[item.id] = (peer, way.to, item.title)
        if trySend(.handoff(item: item), way.to) { return }
        passed[item.id] = nil
        send(.handoffResult(id: item.id, ok: false, detail: say("{} is not reachable right now", nameOf(way.to))), peer)
    }

    private func opened(_ id: String, _ ok: Bool, _ detail: String, _ peer: String) {
        let way = passed[id].flatMap { $0.to == peer ? $0 : nil }
        if !ok { say(toast: detail.isEmpty ? say("{} could not open it", nameOf(peer)) : detail) }
        guard let way else { return }
        passed[id] = nil
        if ok { say(toast: say("Continuing {} on {}", way.title, nameOf(peer)).replacingOccurrences(of: "  ", with: " ")) }
        // Only now does the first one pause.
        send(.handoffResult(id: id, ok: ok, detail: detail), way.from)
    }

    func loud(_ on: String, _ percent: Int) {
        volumes[on] = percent
        send(.setVolume(percent: UInt8(clamping: percent)), on)
    }

    func open(_ a: Arrival) {
        arrival = nil
        guard let url = URL(string: linkAtPosition(item: a.item)) else { return }
        UIApplication.shared.open(url) { ok in
            self.send(.handoffResult(id: a.item.id, ok: ok, detail: ok ? "" : self.say("{} has no app for this link", self.name)), a.from)
        }
    }

    private func received(_ item: Handoff, _ peer: String) {
        guard isSafeToOpen(url: item.url) else {
            send(.handoffResult(id: item.id, ok: false, detail: say("{} refused to open that kind of link", name)), peer)
            return
        }
        let a = Arrival(from: peer, item: item)
        if !item.waits && UIApplication.shared.applicationState == .active { return open(a) }
        withAnimation { arrival = a }
        if UIApplication.shared.applicationState != .active {
            tell(item.title.isEmpty ? say("Open the link") : item.title, say("From {}", item.from.isEmpty ? nameOf(peer) : item.from))
        }
    }

    // Files, links and texts

    /// Something that was copied or shared: a link opens there, a text can be pasted there.
    func give(_ text: String, to peer: Peer) {
        let short = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if let item = handoffFromLink(url: short, title: "") {
            if trySend(.handoff(item: item), peer.id) { say(toast: say("Opening it on {}", peer.name)) }
        } else if trySend(.clipboard(text: String(text.prefix(1_000_000))), peer.id) {
            say(toast: say("Copied on {}", peer.name))
        }
    }

    /// Files that are kept in a folder of ours until they are there, see [Outbox].
    func give(_ files: [URL], to peer: String) {
        guard let node, !files.isEmpty else { return }
        do {
            let id = try node.sendFiles(peer: peer, files: Outbox.sources(files))
            Outbox.belongs(files, to: id)
        } catch { say(toast: words(of: error)) }
    }

    func cancel(_ t: TransferUpdate) { node?.cancelTransfer(id: t.id) }
    func clearTransfers() { withAnimation { transfers.removeAll { $0.isOver } } }

    // Looking through another device

    func browse(_ on: String, _ path: String = "", find: String = "") {
        folder = Folder(on: on, path: path, find: find)
        trySend(.folderAsk(path: path, find: find), on)
    }

    func stopBrowsing() { folder = nil }

    func preview(_ e: Entry) {
        guard let f = folder, !e.folder, hasPreview(name: e.name), f.previews[f.full(e)] == nil else { return }
        folder?.previews[f.full(e)] = .some(nil)
        send(.previewAsk(path: f.full(e)), f.on)
    }

    func fetch(_ e: Entry) {
        guard let f = folder, trySend(.fileWant(path: f.full(e)), f.on) else { return }
        say(toast: say("Getting {} from {}", (e.name as NSString).lastPathComponent, nameOf(f.on)))
    }

    private var looksAtPhotos = false
    private var glancesAtPhotos = false

    /// The latest pictures on other phones, from now on.
    func lookAtPhotos() {
        guard !looksAtPhotos else { return }
        looksAtPhotos = true
        for d in online { send(.photosAsk, d.id) }
    }

    /// The same for the first page, where nobody has asked for them. So it is not done over mobile data.
    func glanceAtPhotos() {
        guard !glancesAtPhotos else { return }
        glancesAtPhotos = true
        for d in online where !d.outside { send(.photosAsk, d.id) }
    }

    func fetch(_ photo: Photo, _ on: String) {
        guard trySend(.photoWant(id: photo.id), on) else { return }
        say(toast: say("Getting {} from {}", photo.name, nameOf(on)))
    }

    // The rest

    func act(_ on: String, _ a: Ability) { trySend(.do(id: a.id), on) }
    func ring(_ on: String, _ yes: Bool = true) { trySend(.ring(on: yes), on) }

    func stopRinging() {
        if let r = ringing { send(.ring(on: false), r) }
        ringing = nil
        ringer.stop()
    }

    func see(_ peer: String, camera: Bool = false) { look(.init(id: UUID().uuidString.lowercased(), peer: peer, camera: camera, offered: false)) }

    func look(_ r: Sight.Request) {
        offered = nil
        seen?.close()
        seen = Sight(r)
    }

    /// Only seen while the app is not, and only if that was allowed.
    private func tell(_ title: String, _ text: String) {
        let c = UNMutableNotificationContent()
        (c.title, c.body, c.sound) = (title, text, .default)
        UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: UUID().uuidString, content: c, trigger: nil))
    }

    private func words(of e: Error) -> String {
        guard case .Failed(let message)? = e as? WunooError else { return e.localizedDescription }
        return message.prefix(1).uppercased() + message.dropFirst()
    }

    // What comes in

    /// Called by the core on a thread of its own.
    private final class Sink: EventSink, @unchecked Sendable {
        func onEvent(event: Event) { DispatchQueue.main.async { MainActor.assumeIsolated { Wunoo.shared.handle(event) } } }
    }

    private func handle(_ e: Event) {
        switch e {
        case .peers(let all): withAnimation(.spring(response: 0.4, dampingFraction: 0.85)) { peers = all }
            news.unpaired(paired)
        // Only a computer has a way in.
        case .door: break
        case .joined(_, let name, let through): say(toast: say("{} joined your devices, through {}", name, through))
        case .connected(let peer):
            tellBattery(to: peer)
            send(.media(players: []), peer)
            news.connected(peer)
            if let f = folder, f.on == peer { send(.folderAsk(path: f.path, find: f.find), peer) }
            if looksAtPhotos || glancesAtPhotos && !peers.contains(where: { $0.id == peer && $0.outside }) { send(.photosAsk, peer) }
        case .disconnected(let peer):
            withAnimation { (there[peer], calls[peer]) = (nil, nil) }
            news.disconnected(peer)
            (volumes[peer], abilities[peer], passing[peer], photos[peer]) = (nil, nil, nil, nil)
            if ringing == peer { stopRinging() }
            if offered?.peer == peer { offered = nil }
        case .pairCode(let peer, let name, let c):
            (code, pairing) = (Code(peer: peer, name: name, code: c), true)
        case .pairFinished(_, let name, let ok, let reason):
            (code, pairing) = (nil, false)
            pairError = ok ? nil : reason.prefix(1).uppercased() + reason.dropFirst()
            if ok {
                UINotificationFeedbackGenerator().notificationOccurred(.success)
                say(toast: say("Paired with {}", name))
            }
        case .transfer(let u): moved(u)
        case .message(let peer, let msg): handle(msg, peer)
        }
    }

    private func moved(_ u: TransferUpdate) {
        if let i = transfers.firstIndex(where: { $0.id == u.id }) { transfers[i] = u } else { withAnimation { transfers.insert(u, at: 0) } }
        transfers = Array(transfers.prefix(50))
        guard u.isOver else { return }
        Outbox.over(u.id)
        if u.direction == .incoming && u.state == .done { publish() }
        if u.state == .done && UIApplication.shared.applicationState != .active {
            tell(u.title, u.direction == .incoming ? say("From {}", nameOf(u.peer)) : say("To {}", nameOf(u.peer)))
        }
    }

    /// What is all there goes to where the app Files shows it.
    private func publish() {
        let all = (try? FileManager.default.contentsOfDirectory(at: Home.arrives, includingPropertiesForKeys: nil, options: .skipsHiddenFiles)) ?? []
        for f in all {
            let (name, end) = (f.deletingPathExtension().lastPathComponent, f.pathExtension)
            var (to, n) = (Self.downloads.appendingPathComponent(f.lastPathComponent), 1)
            while FileManager.default.fileExists(atPath: to.path) {
                n += 1
                to = Self.downloads.appendingPathComponent("\(name) (\(n))" + (end.isEmpty ? "" : "." + end))
            }
            guard (try? FileManager.default.moveItem(at: f, to: to)) != nil else { continue }
            for i in transfers.indices { transfers[i].saved = transfers[i].saved.map { $0 == f.path || $0.hasPrefix(f.path + "/") ? to.path + $0.dropFirst(f.path.count) : $0 } }
        }
    }

    private func handle(_ msg: Msg, _ peer: String) {
        switch msg {
        case .media(let players): withAnimation(.spring(response: 0.4, dampingFraction: 0.85)) { there[peer] = Remote(players: players, at: Date()) }
        case .volume(let percent): volumes[peer] = Int(percent)
        case .abilities(let list): abilities[peer] = Array(list.prefix(64))
        case .clipboard(let text): if takesClipboard { UIPasteboard.general.setItems([["public.utf8-plain-text": text]], options: [.localOnly: true]) }
        case .copied(let name, let kind, _, _, _, _, _): if takesClipboard { copied(peer, name, kind) }
        case .handoff(let item): given(item, peer)
        case .handoffRequest: send(.problem(text: say("Nothing is playing on {}", name)), peer)
        case .handoffResult(let id, let ok, let detail): opened(id, ok, detail, peer)
        case .folder(let path, let find, let allowed, let entries, let more, let error):
            guard var f = folder, f.on == peer, f.path == path, f.find == find else { return }
            (f.entries, f.more) = (entries, more)
            let phone = peers.first { $0.id == peer }.map { $0.kind == .phone || $0.kind == .tablet } == true
            f.problem = allowed ? error : phone
                ? say("Allow \"All files\" in Wunoo's settings on {} first", nameOf(peer))
                : say("Choose a folder to share in Wunoo's settings on {} first", nameOf(peer))
            folder = f
        case .preview(let path, let image): if folder?.on == peer { folder?.previews[path] = image }
        case .folderAsk(let path, let find): answer(peer, path, find)
        case .previewAsk(let path): preview(for: peer, path)
        case .fileWant(let path): fetched(by: peer, path)
        case .photosAsk: send(.photos(allowed: false, photos: []), peer)
        case .photos(let allowed, let all): photos[peer] = allowed ? all : nil
        case .ring(let on):
            if on {
                ringing = peer
                ringer.start()
            } else if ringing == peer {
                ringing = nil
                ringer.stop()
            }
        case .screenOffer(let id, let monitor): offered = .init(id: id, peer: peer, camera: false, offered: true, monitor: monitor)
        case .screenHands(let id, let on): if seen?.request.id == id { seen?.usable = on }
        case .screenSound(let id, let may, let on): if seen?.request.id == id { seen?.sound(may: may, on: on) }
        case .playAlong(let id): playAlong(id, peer)
        case .screenEnd(let id, let reason):
            if offered?.id == id { offered = nil }
            if let a = along, a.id == id, a.peer == peer {
                noLongerAlong()
                if !reason.isEmpty { say(toast: reason) }
            }
            if let s = seen, s.request.id == id, s.request.peer == peer {
                s.close()
                if !reason.isEmpty { say(toast: reason) }
            }
        // iOS lets no app show the screen of the whole phone without an extension, which is still to come.
        case .screenAsk(let id, _, _, _, _, _): send(.screenEnd(id: id, reason: say("{} cannot show its screen yet", name)), peer)
        case .cameraAsk(let id, _, _, _): send(.screenEnd(id: id, reason: say("{} cannot lend its camera yet", name)), peer)
        case .notificationPosted(let n):
            if news.posted(peer, n) && UIApplication.shared.applicationState != .active { tell(n.title, n.text) }
        case .notificationRemoved(let key): news.removed(peer, key)
        case .replyDone(let key, let text, let ok): news.answered(peer, key, text, ok)
        case .call(let phase, let number, let name, let photo, _, let app):
            let who = !name.isEmpty ? name : !number.isEmpty ? number : say("Unknown number")
            withAnimation(.spring(response: 0.4, dampingFraction: 0.85)) { calls[peer] = phase == .idle ? nil : Call(who: who, app: app, rings: phase == .ringing, photo: photo) }
        case .problem(let text):
            passing[peer] = nil
            say(toast: text)
        default: break
        }
    }

    /// A picture that was copied elsewhere. It is only fetched once somebody pastes it.
    private func copied(_ peer: String, _ name: Data, _ kind: String) {
        guard let node else { return }
        let type = kind == "image/jpeg" ? "public.jpeg" : "public.png"
        let p = NSItemProvider()
        p.registerDataRepresentation(forTypeIdentifier: type, visibility: .all) { done in
            DispatchQueue.global(qos: .userInitiated).async {
                do { done(try node.copied(peer: peer, name: name, patience: 20_000), nil) } catch { done(nil, error) }
            }
            return nil
        }
        UIPasteboard.general.setItemProviders([p], localOnly: true, expirationDate: nil)
    }

    // What others may see of this device: what they sent here, if that is switched on.

    private func answer(_ peer: String, _ path: String, _ find: String) {
        guard showsFiles, let node else {
            send(.folder(path: path, find: find, allowed: false, entries: [], more: false, error: nil), peer)
            return
        }
        work.async {
            let msg: Msg
            do {
                let look = try lookInFolder(root: Self.downloads.path, path: path, find: find)
                msg = .folder(path: path, find: find, allowed: true, entries: look.entries, more: look.more, error: nil)
            } catch { msg = .folder(path: path, find: find, allowed: true, entries: [], more: false, error: error.localizedDescription) }
            _ = node.send(peer: peer, msg: msg)
        }
    }

    private func preview(for peer: String, _ path: String) {
        guard showsFiles, let node else { return }
        Task.detached {
            guard let file = try? fileInFolder(root: Self.downloads.path, path: path) else { return }
            let image = await Small.square(URL(fileURLWithPath: file)) ?? Data()
            _ = node.send(peer: peer, msg: .preview(path: path, image: image))
        }
    }

    private func fetched(by peer: String, _ path: String) {
        guard showsFiles, let node else { return }
        work.async {
            do { _ = try node.sendFiles(peer: peer, files: pickFromFolder(root: Self.downloads.path, path: path)) }
            catch { _ = node.send(peer: peer, msg: .problem(text: error.localizedDescription)) }
        }
    }
}

extension Peer: Identifiable {
    var isOnline: Bool { status == .connected }

    @MainActor var about: String {
        guard isOnline else { return say("Out of reach") }
        guard let battery else { return "" }
        return charging ? say("{}% charging", battery) : "\(battery)%"
    }
}

extension TransferUpdate: Identifiable {
    var isOver: Bool { [.done, .failed, .cancelled].contains(state) }
}

#if DEBUG
/// Devices that are not there, for pictures of all pages. See scripts/ios-pictures.sh.
extension Wunoo {
    static let pretends = ProcessInfo.processInfo.environment["WUNOO_PRETEND"] != nil

    /// A cover, from one colour to another.
    private func drawn(_ green: CGFloat = 0.42) -> Data {
        UIGraphicsImageRenderer(size: CGSize(width: 320, height: 180)).jpegData(withCompressionQuality: 0.9) { c in
            let of = [UIColor(red: 0.08, green: green, blue: 0.5, alpha: 1), UIColor(red: 0.9, green: 0.78, blue: 0.42, alpha: 1)].map(\.cgColor)
            guard let g = CGGradient(colorsSpace: nil, colors: of as CFArray, locations: nil) else { return }
            c.cgContext.drawLinearGradient(g, start: .zero, end: CGPoint(x: 320, y: 180), options: [])
        }
    }

    /// What they would say when something goes from one of them to another.
    private func answers(_ msg: Msg, _ from: String) -> Bool {
        let back: Msg
        switch msg {
        case .handoffRequest:
            let p = there[from]?.first
            back = .handoff(item: Handoff(
                id: "h", url: "https://www.youtube.com/watch?v=aaaaaaaaaaa", title: p?.title ?? "", subtitle: "", positionMs: p?.positionMs,
                durationMs: p?.durationMs, playing: true, from: "", waits: false, speed: nil
            ))
        case .handoff(let item): back = .handoffResult(id: item.id, ok: true, detail: "")
        default: return false
        }
        Task { handle(back, from) }
        return true
    }

    func pretend() {
        known = true
        func one(_ id: String, _ name: String, _ kind: DeviceKind, _ status: PeerStatus, _ battery: UInt8?, _ signal: Signal? = nil) -> Peer {
            Peer(id: id, name: name, kind: kind, os: "", status: status, battery: battery, charging: false, signal: signal, camera: kind == .phone, microphone: false, along: true, bluetooth: false, outside: false)
        }
        if ["first", "code"].contains(ProcessInfo.processInfo.environment["WUNOO_PRETEND"]) {
            peers = [one("d", "Living room tablet", .tablet, .nearby, nil)]
            return
        }
        peers = [
            one("a", "Ana's phone", .phone, .connected, 82, Signal(bars: 3, kind: "5G")), one("b", "Desk", .laptop, .connected, 64),
            one("c", "Living room tablet", .tablet, .connected, 35), one("d", "Work laptop", .laptop, .offline, nil),
        ]
        there["b"] = Remote(players: [Player(
            id: "1", app: "YouTube", title: "How a lighthouse lens is made", artist: "Workshop films", album: "", playing: true, positionMs: 87_000,
            durationMs: 254_000, canSeek: true, canNext: true, canPrevious: true, url: nil, art: ProcessInfo.processInfo.environment["WUNOO_COVER"].map { _ in drawn() }, speed: nil
        )], at: Date())
        volumes["b"] = 60
        photos["a"] = (0 ..< 9).map { Photo(id: "\($0)", name: "\($0).jpg", takenMs: 0, thumb: drawn(0.1 + CGFloat($0) * 0.09)) }
        if ProcessInfo.processInfo.environment["WUNOO_PAGE"] == "messages" { news.pretend() }
        func moves(_ id: String, _ d: Direction, _ s: TransferState, _ t: String, _ done: UInt64) -> TransferUpdate {
            TransferUpdate(id: id, peer: "b", direction: d, state: s, title: t, fileCount: 1, totalBytes: 90_000_000, doneBytes: done, bytesPerSecond: 18_000_000, saved: [], error: nil, photos: false)
        }
        transfers = [moves("1", .outgoing, .active, "holiday.mp4", 38_000_000), moves("2", .incoming, .done, "Report.pdf", 90_000_000)]
    }
}
#endif
