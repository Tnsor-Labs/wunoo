import SwiftUI
import UniformTypeIdentifiers

/// What appears when somebody taps Share, then Wunoo: the devices, and nothing else. It is this device while
/// it is open, so what is shared goes over at once, and nobody has to leave the app they are in.
@objc(ShareController) final class ShareController: UIViewController {
    private var parcel: Parcel?

    override func viewDidLoad() {
        super.viewDidLoad()
        let all = (extensionContext?.inputItems as? [NSExtensionItem] ?? []).flatMap { $0.attachments ?? [] }
        let p = Parcel(all) { [weak self] in self?.extensionContext?.completeRequest(returningItems: nil) }
        parcel = p
        let page = UIHostingController(rootView: SharePage(parcel: p).modifier(Themed()))
        addChild(page)
        page.view.frame = view.bounds
        page.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(page.view)
        page.didMove(toParent: self)
        p.begin()
    }

    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        parcel?.leave()
    }
}

/// What is to be sent, and where it can go.
@MainActor final class Parcel: ObservableObject {
    enum What {
        case link(Handoff)
        case text(String)
        case files([URL])
    }

    @Published private(set) var what: What?
    @Published private(set) var devices: [Peer] = []
    @Published private(set) var known = false
    @Published private(set) var to: Peer?
    /// How far it is. 1 when it is there.
    @Published private(set) var far = 0.0
    @Published private(set) var problem: String?

    private let items: [NSItemProvider]
    private let close: () -> Void
    private let turn = Holder()
    private let work = DispatchQueue(label: "wunoo.share", qos: .userInitiated)
    private var node: Node?
    private var near: Nearby?
    private var transfer: String?
    /// It has been handed to the core, which keeps it.
    private var given = false
    private var over = false

    init(_ items: [NSItemProvider], close: @escaping () -> Void) {
        (self.items, self.close) = (items, close)
    }

    func begin() {
        Task {
            what = await read()
            if what == nil { problem = say("That cannot be read") }
        }
        guard Home.shared != nil else { return problem = say("This Wunoo was installed without the right to share. Open it, and send from there.") }
        let kind: DeviceKind = isPad ? .tablet : .phone
        let (os, name) = ("\(UIDevice.current.systemName) \(UIDevice.current.systemVersion)", Home.name)
        let (turn, sink) = (turn, Sink(self))
        work.async {
            guard turn.take(patience: 5) else {
                return DispatchQueue.main.async { MainActor.assumeIsolated { self.problem = self.say("Wunoo is busy. Try again in a moment.") } }
            }
            let started = Result { try Home.start(name, kind, os, port: 0, sink) }
            DispatchQueue.main.async { MainActor.assumeIsolated { self.begun(started) } }
        }
    }

    private func begun(_ r: Result<Node, Error>) {
        guard !over else {
            try? r.get().shutdown()
            return turn.give()
        }
        switch r {
        case .failure(let e): problem = e.localizedDescription
        case .success(let n):
            node = n
            devices = n.peers().filter { $0.status != .nearby }
            known = true
            near = Nearby(
                id: n.id(), name: Home.name, kind: isPad ? "tablet" : "phone", port: n.port(),
                found: { n.found(id: $0, name: $1, kind: $2, addrs: $3) }, lost: { n.lost(label: $0) }
            )
        }
    }

    /// Ends all, so that the app can be this device again.
    func leave() {
        guard !over else { return }
        over = true
        near?.stop()
        if let node {
            node.shutdown()
            turn.give()
        }
        node = nil
    }

    func cancel() {
        if let transfer, far < 1 { node?.cancelTransfer(id: transfer) }
        close()
    }

    func give(_ d: Peer) {
        guard to == nil, let node, let what else { return }
        withAnimation(.spring(response: 0.35, dampingFraction: 0.85)) { to = d }
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
        switch what {
        case .files(let files):
            do {
                let id = try node.sendFiles(peer: d.id, files: Outbox.sources(files))
                Outbox.belongs(files, to: id)
                (transfer, given) = (id, true)
            } catch { problem = error.localizedDescription }
        case .link(let item): say(.handoff(item: item), d)
        case .text(let t): say(.clipboard(text: String(t.prefix(1_000_000))), d)
        }
    }

    /// Links and texts are not kept, so that device has to be there.
    private func say(_ m: Msg, _ d: Peer) {
        given = node?.send(peer: d.id, msg: m) == true
        if given {
            // A link is there once it says that it was opened, or was not.
            if case .text = what { arrived() }
        } else {
            to = nil
            problem = fill("{} is not reachable right now", [d.name])
        }
    }

    private func say(_ text: String, _ with: CustomStringConvertible...) -> String { fill(text, with) }

    private func arrived() {
        withAnimation { far = 1 }
        UINotificationFeedbackGenerator().notificationOccurred(.success)
        Task {
            // Long enough to be seen, and for the last words to go out.
            try? await Task.sleep(for: .milliseconds(900))
            close()
        }
    }

    private final class Sink: EventSink, @unchecked Sendable {
        private weak var parcel: Parcel?
        init(_ p: Parcel) { parcel = p }
        func onEvent(event: Event) { DispatchQueue.main.async { MainActor.assumeIsolated { self.parcel?.handle(event) } } }
    }

    private func handle(_ e: Event) {
        switch e {
        case .peers(let all): withAnimation { devices = all.filter { $0.status != .nearby } }
        case .transfer(let u) where u.id == transfer:
            if u.state == .active { far = Double(u.doneBytes) / Double(max(u.totalBytes, 1)) * 0.99 }
            if u.state == .done { Outbox.over(u.id); arrived() }
            if u.state == .failed || u.state == .cancelled {
                Outbox.over(u.id)
                problem = u.error ?? say("It did not work")
            }
        case .message(let peer, .handoffResult(_, let ok, let detail)) where peer == to?.id:
            if ok { arrived() } else { problem = detail.isEmpty ? say("{} could not open it", to?.name ?? "") : detail }
        default: break
        }
    }

    // What was shared

    private func read() async -> What? {
        // An app that shares a link often shares a picture of the page with it.
        for i in items where i.hasItemConformingToTypeIdentifier(UTType.url.identifier) && !i.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) {
            if let u = try? await i.loadItem(forTypeIdentifier: UTType.url.identifier) as? URL, let item = handoffFromLink(url: u.absoluteString, title: "") { return .link(item) }
        }
        var files: [URL] = []
        for i in items where !i.hasItemConformingToTypeIdentifier(UTType.plainText.identifier) || i.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) {
            if let f = await file(i) { files.append(f) }
        }
        if !files.isEmpty { return .files(files) }
        for i in items where i.hasItemConformingToTypeIdentifier(UTType.plainText.identifier) {
            guard let t = try? await i.loadItem(forTypeIdentifier: UTType.plainText.identifier) as? String else { continue }
            // Some apps put the link into a sentence.
            let links = try? NSDataDetector(types: NSTextCheckingResult.CheckingType.link.rawValue).matches(in: t, range: NSRange(t.startIndex..., in: t))
            if links?.count == 1, let u = links?.first?.url, let item = handoffFromLink(url: u.absoluteString, title: "") { return .link(item) }
            return .text(t)
        }
        return nil
    }

    private func file(_ i: NSItemProvider) async -> URL? {
        guard let type = i.registeredTypeIdentifiers.first(where: { UTType($0)?.conforms(to: .data) == true || UTType($0)?.conforms(to: .fileURL) == true }) else { return nil }
        let copy: URL? = await withCheckedContinuation { done in
            // It is only there until this returns.
            _ = i.loadFileRepresentation(forTypeIdentifier: type) { url, _ in done.resume(returning: url.flatMap { try? Outbox.take($0) }) }
        }
        if let copy { return copy }
        // Such as a picture that is only in the memory of that app.
        let d: Data? = await withCheckedContinuation { done in _ = i.loadDataRepresentation(forTypeIdentifier: type) { d, _ in done.resume(returning: d) } }
        let end = UTType(type)?.preferredFilenameExtension.map { "." + $0 } ?? ""
        return d.flatMap { try? Outbox.take($0, (i.suggestedName ?? say("Picture")) + end) }
    }
}

private struct SharePage: View {
    @Environment(\.palette) private var p
    @ObservedObject var parcel: Parcel

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text(title).font(.heading).lines(2).accessibilityAddTraits(.isHeader)
                Spacer()
                Button(parcel.to != nil && parcel.far < 1 ? say("Cancel") : say("Done")) { parcel.cancel() }.font(.strong).frame(minHeight: 44)
            }
            if let why = parcel.problem { Text(why).foregroundStyle(p.danger) }
            ScrollView {
                VStack(spacing: 8) {
                    ForEach(parcel.devices, id: \.id) { d in row(d) }
                    if parcel.known && parcel.devices.isEmpty { Text(say("No device yet")).foregroundStyle(p.muted).padding(.top, 24) }
                }
            }
        }
        .padding(20).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top).background(p.ground.ignoresSafeArea())
    }

    private var title: String {
        switch parcel.what {
        case .link: return say("Open the link on")
        case .text: return say("Send the text to")
        case .files(let f): return f.count == 1 ? say("Send {} to", f[0].lastPathComponent) : say("Send {} files to", f.count)
        case nil: return "Wunoo"
        }
    }

    private func row(_ d: Peer) -> some View {
        let (on, chosen) = (d.status == .connected, parcel.to?.id == d.id)
        // Files wait for a device that is away.
        var waits = false
        if case .files = parcel.what { waits = true }
        return Button { parcel.give(d) } label: {
            HStack(spacing: 14) {
                Image(systemName: kindIcon(d.kind)).font(.system(size: 20, weight: .medium)).frame(width: 28)
                VStack(alignment: .leading, spacing: 2) {
                    Text(d.name).font(.strong).lines(1)
                    if !on { Text(chosen ? say("It goes over once {} is back and Wunoo is open here.", d.name) : say("Out of reach")).font(.little) }
                }
                Spacer()
                if chosen { Image(systemName: parcel.far < 1 ? "arrow.up.circle.fill" : "checkmark.circle.fill").font(.system(size: 22)) }
            }
            .padding(18).frame(maxWidth: .infinity)
            // The card itself fills as it goes over.
            .background(alignment: .leading) {
                GeometryReader { g in
                    (on ? p.idle : p.surface)
                    if chosen { p.there.frame(width: g.size.width * parcel.far).animation(.linear(duration: 0.2), value: parcel.far) }
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: 24, style: .continuous)).rim(RoundedRectangle(cornerRadius: 24, style: .continuous)).foregroundStyle(on ? p.onIdle : p.ink)
        }
        .buttonStyle(Gives()).disabled(parcel.what == nil || parcel.to != nil || (!on && !waits)).opacity(parcel.to != nil && !chosen ? 0.4 : 1)
    }
}
