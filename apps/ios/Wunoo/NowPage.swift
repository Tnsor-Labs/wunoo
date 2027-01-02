import SwiftUI
import UniformTypeIdentifiers

/// Every device and what it plays, this one below, where the thumb is.
struct NowPage: View {
    @EnvironmentObject private var w: Wunoo
    @Environment(\.palette) private var p
    @Environment(\.horizontalSizeClass) private var wide

    var body: some View {
        ScrollView {
            if wide == .regular {
                HStack(alignment: .top, spacing: 8) {
                    VStack(spacing: 18) {
                        HereCard()
                        if w.photosFirst { Shots(row: false) }
                    }
                    .frame(maxWidth: 340).onAppear { if w.photosFirst { w.glanceAtPhotos() } }
                    VStack(spacing: 8) { others }
                }
                .padding(12)
            } else {
                VStack(spacing: 8) {
                    others
                    HereCard()
                }
                .padding(12)
            }
        }
    }

    @ViewBuilder private var others: some View {
        ForEach(w.calls.sorted { $0.key < $1.key }, id: \.key) { CallCard(on: $0.key, call: $0.value) }
        ForEach(w.paired) { DeviceCard(device: $0) }
    }
}

private struct DeviceCard: View {
    @EnvironmentObject private var w: Wunoo
    @Environment(\.palette) private var p
    let device: Peer
    @Environment(\.dynamicTypeSize) private var letters
    @State private var picks = false
    @State private var asks: Ability?

    private var player: Player? { device.isOnline ? w.there[device.id]?.first : nil }
    private var tint: Tint? { w.lendsColours ? Tint.of(player?.art) : nil }
    private var fill: Color { tint?.card ?? (device.isOnline ? p.idle : p.surface) }
    private var ink: Color { tint != nil ? .white : device.isOnline ? p.onIdle : p.ink }

    var body: some View {
        // With very large letters a name needs all of the width.
        let large = letters.isAccessibilitySize
        let line = large ? AnyLayout(VStackLayout(alignment: .leading, spacing: 4)) : AnyLayout(HStackLayout(spacing: 4))
        VStack(alignment: .leading, spacing: 12) {
            line {
                Menu { more } label: {
                    HStack(spacing: 12) {
                        Image(systemName: kindIcon(device.kind)).font(.system(size: 20, weight: .medium)).frame(width: 28)
                        VStack(alignment: .leading, spacing: 0) {
                            HStack(spacing: 6) {
                                Text(device.name).font(.heading).lineLimit(large ? 3 : 1).minimumScaleFactor(0.75).multilineTextAlignment(.leading)
                                if device.isOnline { Image(systemName: "chevron.down").font(.system(size: 12, weight: .bold)) }
                            }
                            HStack(spacing: 6) {
                                let about = device.about
                                if !about.isEmpty { Text(about) }
                                if device.isOnline, let s = device.signal {
                                    Image(systemName: "cellularbars", variableValue: Double(s.bars) / 4).accessibilityLabel(say("{} of 4 bars", s.bars))
                                    Text(s.kind)
                                }
                                if device.outside { Image(systemName: "globe").accessibilityLabel(say("Through the internet")) }
                            }
                            .font(.little).lineLimit(1)
                        }
                    }
                    .frame(minHeight: 46).contentShape(Rectangle())
                }
                .disabled(!device.isOnline)
                if !large { Spacer(minLength: 0) }
                HStack(spacing: 4) {
                    if device.isOnline { Round(icon: "eye", label: say("See the screen of {}", device.name), ink: ink) { w.see(device.id) } }
                    Round(icon: "arrow.up.to.line", label: say("Send files to {}", device.name), ink: ink) { picks = true }
                }
            }
            if let player { Playing(on: device.id, player: player, at: w.there[device.id]?.at ?? .now, ink: ink, fill: fill).transition(.opacity) }
        }
        .padding(.vertical, 12).padding(.leading, 18).padding(.trailing, 12).slab(tint.map { AnyShapeStyle($0.fill) } ?? AnyShapeStyle(fill), ink)
        .takes(device.isOnline ? device.id : nil, ink)
        .giving(when: $picks, to: device.id)
        .confirmationDialog(asks.map { "\($0.name) \(device.name)?" } ?? "", isPresented: Binding(get: { asks != nil }, set: { if !$0 { asks = nil } }), titleVisibility: .visible, presenting: asks) { a in
            Button(a.name, role: .destructive) { w.act(device.id, a) }
        }
    }

    @ViewBuilder private var more: some View {
        if device.camera { Button { w.see(device.id, camera: true) } label: { Label(say("See through the camera of {}", device.name), systemImage: "camera") } }
        Button { w.ring(device.id) } label: { Label(say("Ring"), systemImage: "bell") }
        ForEach(w.abilities[device.id] ?? [], id: \.id) { a in
            Button {
                // What is only for its owner, they have to prove first.
                Task { if await Owner.proves(a.prove, "\(a.name) \(device.name)") { if a.sure { asks = a } else { w.act(device.id, a) } } }
            } label: { Label(a.name, systemImage: a.on ? "checkmark" : sign(a.sign)) }
        }
    }

    private func sign(_ s: String) -> String {
        switch s {
        case "light": return "flashlight.on.fill"
        case "lock": return "lock"
        case "unlock": return "lock.open"
        case "sleep": return "moon"
        case "off": return "power"
        case "restart": return "arrow.clockwise"
        default: return "bolt"
        }
    }
}

/// What plays there, and the button that brings it here.
private struct Playing: View {
    @EnvironmentObject private var w: Wunoo
    @Environment(\.palette) private var p
    let on: String
    let player: Player
    let at: Date
    let ink, fill: Color
    @Environment(\.dynamicTypeSize) private var letters
    @State private var pulled: Double?

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 14) {
                // Resting a finger on it takes it into the hand.
                HStack(spacing: 14) {
                    if let art = player.art.flatMap(UIImage.init(data:)) {
                        Image(uiImage: art).resizable().aspectRatio(contentMode: .fill).frame(width: art.size.width > art.size.height * 1.3 ? 100 : 60, height: 60)
                            .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous)).accessibilityHidden(true)
                    }
                    VStack(alignment: .leading, spacing: 2) {
                        Text(player.title.isEmpty ? player.app : player.title).font(.strong).lineLimit(letters.isAccessibilitySize ? 5 : 2)
                        Text([player.artist, player.app].filter { !$0.isEmpty }.joined(separator: ", ")).font(.little).lineLimit(letters.isAccessibilitySize ? 2 : 1)
                    }
                }
                .contentShape(Rectangle())
                .onDrag {
                    w.held = (on, player)
                    let p = NSItemProvider()
                    // What is in it nobody needs: it never leaves this app.
                    p.registerDataRepresentation(forTypeIdentifier: UTType.playing.identifier, visibility: .ownProcess) { done in
                        done(Data(), nil)
                        return nil
                    }
                    return p
                } preview: { InHand(player: player) }
                Spacer(minLength: 0)
                Round(icon: player.playing ? "pause.fill" : "play.fill", label: player.playing ? say("Pause") : say("Play"), ink: fill, solid: ink) {
                    UIImpactFeedbackGenerator(style: .light).impactOccurred()
                    w.control(on, player, .playPause)
                }
            }
            if let long = player.durationMs, long > 0, player.positionMs != nil {
                TimelineView(.periodic(from: .now, by: player.playing ? 0.5 : 60)) { t in
                    VStack(spacing: 4) {
                        Track(value: pulled ?? now(t.date) / Double(long), ink: ink, active: player.canSeek) { pulled = $0 } done: {
                            w.control(on, player, .seek(positionMs: UInt64($0 * Double(long))))
                            // Until it says so itself.
                            Task { try? await Task.sleep(for: .seconds(1)); pulled = nil }
                        }
                        .accessibilityElement().accessibilityLabel(say("Position")).accessibilityValue(minutes(UInt64(now(t.date))))
                        HStack {
                            Text(minutes(UInt64(max(0, (pulled ?? now(t.date) / Double(long)) * Double(long)))))
                            Spacer()
                            Text(minutes(long))
                        }
                        .font(.little).monospacedDigit()
                    }
                }
            }
            // Very large letters need all of the width.
            if letters.isAccessibilitySize { here }
            HStack(spacing: 8) {
                if player.canPrevious { Round(icon: "backward.end.fill", label: say("Previous"), ink: ink) { w.control(on, player, .previous) } }
                if !letters.isAccessibilitySize { here }
                let others = w.online.filter { $0.id != on }
                if !others.isEmpty {
                    Menu {
                        ForEach(others) { d in Button { w.pass(on, player, to: d.id) } label: { Label(d.name, systemImage: kindIcon(d.kind)) } }
                    } label: {
                        Image(systemName: "arrow.right").font(.system(size: 19, weight: .semibold)).frame(width: 46, height: 46).contentShape(Circle())
                            .overlay { if p.strong { Circle().strokeBorder(ink, lineWidth: 1).padding(2) } }
                    }
                    .accessibilityLabel(say("Continue on…"))
                }
                if player.canNext { Round(icon: "forward.end.fill", label: say("Next"), ink: ink) { w.control(on, player, .next) } }
            }
            if let loud = w.volumes[on] { Loud(percent: loud, ink: ink) { w.loud(on, $0) } }
        }
        .padding(.trailing, 6)
    }

    private var here: some View {
        Button(say("Continue here")) { w.continueHere(on, player) }.buttonStyle(PillStyle(fill: p.here, ink: p.onHere, wide: true))
    }

    private func now(_ d: Date) -> Double {
        let from = Double(player.positionMs ?? 0) + (player.playing ? d.timeIntervalSince(at) * 1000 * Double(player.speed ?? 1) : 0)
        return min(max(from, 0), Double(player.durationMs ?? .max))
    }
}

/// Where it is in what plays. It can be pulled from anywhere on it.
private struct Track: View {
    let value: Double
    let ink: Color
    let active: Bool
    let change: (Double) -> Void
    let done: (Double) -> Void
    @Environment(\.palette) private var p

    var body: some View {
        GeometryReader { g in
            ZStack(alignment: .leading) {
                Capsule().fill(ink.opacity(p.strong ? 0.5 : 0.2))
                Capsule().fill(ink).frame(width: max(5, g.size.width * min(max(value, 0), 1)))
            }
            .frame(height: 5).frame(maxHeight: .infinity).contentShape(Rectangle())
            .gesture(DragGesture(minimumDistance: 0).onChanged { change(part($0.location.x, g)) }.onEnded { done(part($0.location.x, g)) }, including: active ? .all : .none)
        }
        .frame(height: 24)
    }

    private func part(_ x: CGFloat, _ g: GeometryProxy) -> Double { min(max(x / max(g.size.width, 1), 0), 1) }
}

/// How loud it is there: a wide field, so that nobody takes it for the time.
private struct Loud: View {
    let percent: Int
    let ink: Color
    let change: (Int) -> Void

    var body: some View {
        GeometryReader { g in
            ZStack(alignment: .leading) {
                ink.opacity(0.12)
                ink.opacity(0.22).frame(width: g.size.width * CGFloat(percent) / 100)
                Image(systemName: percent == 0 ? "speaker.slash.fill" : "speaker.wave.2.fill").padding(.leading, 18)
            }
            .clipShape(RoundedRectangle(cornerRadius: 18, style: .continuous)).rim(RoundedRectangle(cornerRadius: 18, style: .continuous), ink).contentShape(Rectangle())
            .gesture(DragGesture(minimumDistance: 8).onChanged { change(Int(min(max($0.location.x / max(g.size.width, 1), 0), 1) * 100)) })
        }
        .frame(height: 46)
        .accessibilityElement().accessibilityLabel(say("Volume")).accessibilityValue("\(percent)%")
        .accessibilityAdjustableAction { change(min(max(percent + ($0 == .increment ? 10 : -10), 0), 100)) }
    }
}

/// This device. iOS tells no app what another one plays, so what is to go elsewhere has to be copied.
private struct HereCard: View {
    @EnvironmentObject private var w: Wunoo
    @Environment(\.palette) private var p
    @State private var text: String?
    /// To ask only that tells nobody what it is, and needs no permission.
    @State private var has = UIPasteboard.general.hasStrings

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 12) {
                Image(systemName: isPad ? "ipad" : "iphone").font(.system(size: 20, weight: .medium)).frame(width: 28)
                VStack(alignment: .leading, spacing: 0) {
                    Text(say("This {}", mine)).font(.heading)
                    if let a = w.along { Text(say("Playing along with {}", w.nameOf(a.peer))).font(.little) }
                }
            }
            .frame(minHeight: 46)
            if w.along != nil { Button(say("Stop")) { w.noLongerAlong() }.buttonStyle(PillStyle(fill: p.onHere, ink: p.here)) }
            Text(say("Copy a link or a text in any app, and send it from here to another device."))
            if has, !w.online.isEmpty {
                PasteButton(payloadType: String.self) { all in DispatchQueue.main.async { give(all.first) } }
                    .buttonBorderShape(.capsule).tint(p.onMark) // Its words are always white.
            }
        }
        .onReceive(NotificationCenter.default.publisher(for: UIPasteboard.changedNotification)) { _ in look() }
        .onReceive(NotificationCenter.default.publisher(for: UIApplication.didBecomeActiveNotification)) { _ in look() }
        .padding(.vertical, 12).padding(.horizontal, 18).padding(.bottom, 6).slab(p.here, p.onHere)
        .takes(nil, here: true, p.onHere)
        .confirmationDialog(say("Send to…"), isPresented: Binding(get: { text != nil }, set: { if !$0 { text = nil } }), titleVisibility: .visible, presenting: text) { t in
            ForEach(w.online) { d in Button(d.name) { w.give(t, to: d) } }
        }
    }

    private func look() { withAnimation { has = UIPasteboard.general.hasStrings } }

    private func give(_ t: String?) {
        guard let t, !t.isEmpty else { return }
        if w.online.count == 1 { w.give(t, to: w.online[0]) } else { text = t }
    }
}

extension UTType {
    static let playing = UTType(exportedAs: "app.wunoo.playing")
}

/// What is under the finger while somebody carries it to another device.
private struct InHand: View {
    let player: Player

    var body: some View {
        if let art = player.art.flatMap(UIImage.init(data:)) {
            Image(uiImage: art).resizable().aspectRatio(contentMode: .fill).frame(width: art.size.width > art.size.height * 1.3 ? 150 : 90, height: 90)
        } else {
            Text(player.title.isEmpty ? player.app : player.title).font(.strong).lineLimit(2).frame(maxWidth: 240).padding(14)
        }
    }
}

/// A card that what plays elsewhere can be dropped on, and then it goes on there.
private struct Takes: ViewModifier {
    @EnvironmentObject private var w: Wunoo
    let id: String?
    let here: Bool
    let ink: Color
    @State private var over = false

    func body(content: Content) -> some View {
        content
            .overlay { if over { RoundedRectangle(cornerRadius: 28, style: .continuous).strokeBorder(ink, lineWidth: 4).allowsHitTesting(false) } }
            .onDrop(of: [UTType.playing], delegate: Drop(w: w, id: id, here: here, over: $over))
    }

    private struct Drop: DropDelegate {
        let w: Wunoo
        let id: String?
        let here: Bool
        @Binding var over: Bool

        func validateDrop(info: DropInfo) -> Bool { info.hasItemsConforming(to: [.playing]) && w.held != nil && (here || id != nil && id != w.held?.from) }
        func dropUpdated(info: DropInfo) -> DropProposal? { DropProposal(operation: .move) }
        func dropExited(info: DropInfo) { withAnimation { over = false } }

        func dropEntered(info: DropInfo) {
            UISelectionFeedbackGenerator().selectionChanged()
            withAnimation { over = true }
        }

        func performDrop(info: DropInfo) -> Bool {
            withAnimation { over = false }
            guard let (from, player) = w.held else { return false }
            w.held = nil
            if let id { w.pass(from, player, to: id) } else { w.continueHere(from, player) }
            return true
        }
    }
}

private extension View {
    func takes(_ id: String?, here: Bool = false, _ ink: Color) -> some View { modifier(Takes(id: id, here: here, ink: ink)) }
}
