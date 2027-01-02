import SwiftUI

@main struct WunooApp: App {
    @Environment(\.scenePhase) private var phase

    var body: some Scene {
        WindowGroup {
            Dressed().environmentObject(Wunoo.shared)
                .onOpenURL { Wunoo.shared.open($0) }
                .onReceive(NotificationCenter.default.publisher(for: UIDevice.batteryLevelDidChangeNotification)) { _ in Wunoo.shared.tellBattery() }
                .onReceive(NotificationCenter.default.publisher(for: UIDevice.batteryStateDidChangeNotification)) { _ in Wunoo.shared.tellBattery() }
        }
        .onChange(of: phase) { now in
            switch now {
            case .active: Wunoo.shared.wake()
            case .background: Wunoo.shared.sleep()
            default: break
            }
        }
    }
}

/// The bar below has the colours and letters of the app, too. Those of iOS are too pale to read on ours. SwiftUI
/// can only change what is behind it, and then forgets all the rest, so this goes to the bar itself.
private struct Bar: UIViewControllerRepresentable {
    let p: Palette

    final class Finder: UIViewController {
        var dress: UITabBarAppearance?

        func put() {
            guard let dress, let bar = tabBarController?.tabBar else { return }
            bar.standardAppearance = dress
            bar.scrollEdgeAppearance = dress
        }

        override func didMove(toParent parent: UIViewController?) {
            super.didMove(toParent: parent)
            put()
        }

        override func viewWillAppear(_ animated: Bool) {
            super.viewWillAppear(animated)
            put()
        }
    }

    func makeUIViewController(context: Context) -> Finder { Finder() }

    func updateUIViewController(_ it: Finder, context: Context) {
        it.dress = dressed(p)
        it.put()
    }
}

private func dressed(_ p: Palette) -> UITabBarAppearance {
    let bar = UITabBarAppearance()
    bar.configureWithOpaqueBackground()
    bar.backgroundColor = UIColor(p.ground)
    bar.shadowColor = .clear
    let letters = UIFont(name: "FamiljenGroteskRoman-Medium", size: 11) ?? .systemFont(ofSize: 11)
    for item in [bar.stackedLayoutAppearance, bar.inlineLayoutAppearance, bar.compactInlineLayoutAppearance] {
        for (state, of) in [(item.normal, UIColor(p.muted)), (item.selected, UIColor(p.hereWords))] {
            state.iconColor = of
            state.titleTextAttributes = [.foregroundColor: of, .font: letters]
            state.badgeBackgroundColor = UIColor(p.there)
            state.badgeTextAttributes = [.foregroundColor: UIColor(p.onThere), .font: letters]
        }
    }
    return bar
}

/// All of it, in the colours of the app or in those that a cover lends.
private struct Dressed: View {
    @EnvironmentObject private var w: Wunoo

    var body: some View { Root().modifier(Themed(there: w.cover?.lent)).animation(.easeInOut(duration: 0.4), value: w.cover?.lent) }
}

struct Root: View {
    enum Page: String { case now, messages, touchpad, files, settings }

    @EnvironmentObject private var w: Wunoo
    @Environment(\.palette) private var p
    /// The machine that takes the pictures of all pages says which one.
    @State private var page = Page(rawValue: ProcessInfo.processInfo.environment["WUNOO_PAGE"] ?? "") ?? .now
    @StateObject private var ways = Ways()
    @ObservedObject private var news = Wunoo.shared.news

    var body: some View {
        TabView(selection: $page) {
            Paper { w.paired.isEmpty ? AnyView(PairPage()) : AnyView(NowPage()) }
                .tabItem { Label(alone ? say("Start") : say("Now"), systemImage: "rectangle.on.rectangle") }.tag(Page.now)
            // They have nothing to show until there is another device.
            if !alone {
                Paper { MessagesPage() }.badge(news.new)
                    .tabItem { Label(say("Messages"), systemImage: "bubble.left.and.bubble.right") }.tag(Page.messages)
                Paper { TouchpadPage() }.tabItem { Label(say("Touchpad"), systemImage: "hand.point.up.left") }.tag(Page.touchpad)
                Paper { FilesPage() }.tabItem { Label(say("Files"), systemImage: "folder") }.tag(Page.files)
            }
            Paper { SettingsPage() }.tabItem { Label(say("Settings"), systemImage: "slider.horizontal.3") }.tag(Page.settings)
        }
        .onChange(of: alone) { if $0 && page != .settings { page = .now } }
        .overlay(alignment: .top) { words }
        .sheet(item: $w.code) { CodeSheet(code: $0).modifier(Themed()).interactiveDismissDisabled() }
        .alert(offer, isPresented: Binding(get: { w.offered != nil }, set: { if !$0 { w.offered = nil } }), presenting: w.offered) { r in
            Button(say("Show")) { w.look(r) }
            Button(say("Cancel"), role: .cancel) { w.send(.screenEnd(id: r.id, reason: ""), r.peer) }
        }
        .fullScreenCover(item: $w.seen) { SightPage(sight: $0).id($0.id).environmentObject(w).modifier(Themed()) }
        .fullScreenCover(isPresented: Binding(get: { w.ringing != nil }, set: { if !$0 { w.stopRinging() } })) {
            Found(by: w.ringing.map(w.nameOf) ?? "").environmentObject(w).modifier(Themed())
        }
        .onAppear {
            ways.onChange = { w.networkChanged() }
            // The machine that takes pictures waits for this.
            #if DEBUG
            if Wunoo.pretends { DispatchQueue.main.asyncAfter(deadline: .now() + 1) { FileHandle.standardError.write(Data("seen\n".utf8)) } }
            #endif
        }
    }

    /// No other device is paired, and that is known by now.
    private var alone: Bool { w.known && w.paired.isEmpty }

    private var offer: String {
        guard let r = w.offered else { return "" }
        return r.monitor ? say("Second monitor of {}", w.nameOf(r.peer)) : say("{} shows you its screen", w.nameOf(r.peer))
    }

    /// What came of something, and what came over.
    private var words: some View {
        VStack(spacing: 8) {
            if let a = w.arrival {
                HStack(spacing: 12) {
                    VStack(alignment: .leading) {
                        Text(a.item.title.isEmpty ? a.item.url : a.item.title).font(.strong).lines(1)
                        Text(say("From {}", a.item.from.isEmpty ? w.nameOf(a.from) : a.item.from)).font(.little)
                    }
                    Spacer(minLength: 0)
                    Button(say("Open")) { w.open(a) }.buttonStyle(PillStyle(fill: p.onThere, ink: p.there))
                    Round(icon: "xmark", label: say("Cancel"), ink: p.onThere) { withAnimation { w.arrival = nil } }
                }
                .padding(12).padding(.leading, 8).slab(p.there, p.onThere).transition(.move(edge: .top).combined(with: .opacity))
            }
            if let t = w.toast {
                Text(t.text).font(.strong).padding(.horizontal, 20).padding(.vertical, 14)
                    .background(p.ink, in: RoundedRectangle(cornerRadius: 24, style: .continuous)).foregroundStyle(p.ground)
                    .transition(.move(edge: .top).combined(with: .opacity)).onTapGesture { withAnimation { w.toast = nil } }
            }
        }
        .padding(.horizontal, 12).frame(maxWidth: 560)
    }
}

/// What all pages lie on.
struct Paper<Content: View>: View {
    @Environment(\.palette) private var p
    private let content: Content

    init(@ViewBuilder content: () -> Content) { self.content = content() }

    var body: some View {
        content.frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(LinearGradient(colors: [p.groundThere, p.ground], startPoint: .top, endPoint: .bottom).ignoresSafeArea())
            .background(Bar(p: p).frame(width: 0, height: 0).accessibilityHidden(true))
    }
}

/// Another device looks for this one.
private struct Found: View {
    @EnvironmentObject private var w: Wunoo
    @Environment(\.palette) private var p
    let by: String

    var body: some View {
        VStack(spacing: 24) {
            Image(systemName: "bell.and.waves.left.and.right.fill").font(.system(size: 64))
            Text(say("{} is looking for this {}", by, mine)).font(.display).multilineTextAlignment(.center)
            Button(say("Stop")) { w.stopRinging() }.buttonStyle(PillStyle(fill: p.onThere, ink: p.there, wide: true)).frame(maxWidth: 320)
        }
        .padding(32).frame(maxWidth: .infinity, maxHeight: .infinity).background(p.there.ignoresSafeArea()).foregroundStyle(p.onThere)
    }
}
