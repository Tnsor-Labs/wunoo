import SwiftUI

/// This device as the touchpad and keyboard of a computer.
struct TouchpadPage: View {
    @EnvironmentObject private var w: Wunoo
    @Environment(\.palette) private var p
    @Environment(\.dynamicTypeSize) private var letters
    @Environment(\.verticalSizeClass) private var high
    @State private var slides = false
    @State private var typed = ""
    @FocusState private var types: Bool

    var body: some View {
        if let pc = w.computer { page(pc) } else {
            VStack(alignment: .leading, spacing: 8) {
                Text(say("No computer yet")).font(.heading)
                Text(say("Pair one to use this {} as its touchpad and keyboard.", mine)).foregroundStyle(p.muted)
            }
            .padding(32)
        }
    }

    /// A phone on its side. What height there is, is for the fingers.
    private var low: Bool { high == .compact && !letters.isAccessibilitySize }

    private func page(_ pc: Peer) -> some View {
        let head = low ? AnyLayout(HStackLayout(spacing: 12)) : AnyLayout(VStackLayout(spacing: 8))
        return VStack(spacing: 8) {
            head {
                Picker("", selection: $slides) {
                    Text(say("Pointer")).tag(false)
                    Text(say("Slides")).tag(true)
                }
                .pickerStyle(.segmented).frame(maxWidth: low && w.computers.count > 1 ? 280 : .infinity)
                if w.computers.count > 1 {
                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack { ForEach(w.computers) { c in Button(c.name) { w.choose(c) }.buttonStyle(PillStyle(fill: c.id == pc.id ? p.idle : p.surface, ink: c.id == pc.id ? p.onIdle : p.ink)) } }
                    }
                }
            }
            if slides { show(pc) } else { pad(pc) }
        }
        .padding(12).disabled(!pc.isOnline)
    }

    @ViewBuilder private func pad(_ pc: Peer) -> some View {
        ZStack {
            RoundedRectangle(cornerRadius: 28, style: .continuous).fill(p.idle).rim(RoundedRectangle(cornerRadius: 28, style: .continuous))
            Text(pc.isOnline ? say("Tap to click, two fingers to right-click or scroll. Hold, then move, to drag.") : say("{} is out of reach.", pc.name))
                .multilineTextAlignment(.center).minimumScaleFactor(0.5).padding(letters.isAccessibilitySize ? 16 : 32).foregroundStyle(p.onIdle).allowsHitTesting(false)
            Pad { w.send($0, pc.id) }.accessibilityLabel(say("Move the pointer on {}", pc.name))
        }
        // With large letters there is no room for the keys beside what is typed.
        let large = letters.isAccessibilitySize
        let row = large ? AnyLayout(VStackLayout(spacing: 8)) : AnyLayout(HStackLayout(spacing: 8))
        row {
            // It is typed there at once, and here it can still be seen.
            TextField(say("Type on the computer"), text: $typed, prompt: p.hint(say("Type on the computer"))).focused($types).autocorrectionDisabled().textInputAutocapitalization(.never)
                .padding(.horizontal, 18).frame(minHeight: 48).background(p.surface, in: Capsule()).rim(Capsule())
                .onChange(of: typed) { [typed] now in changed(typed, now, pc) }
                .onSubmit {
                    w.send(.keyPress(key: .enter), pc.id)
                    typed = ""
                    types = true
                }
            HStack(spacing: 8) {
                Button("Esc") { w.send(.keyPress(key: .escape), pc.id) }.buttonStyle(PillStyle(fill: p.raised, ink: p.ink, wide: large))
                Button("Tab") { w.send(.keyPress(key: .tab), pc.id) }.buttonStyle(PillStyle(fill: p.raised, ink: p.ink, wide: large))
            }
        }
    }

    /// What goes at the end is taken away, and what is new is typed.
    private func changed(_ old: String, _ new: String, _ pc: Peer) {
        // It was sent, and the field is empty for what comes next.
        if new.isEmpty && old.count > 1 { return }
        let same = zip(old, new).prefix { $0 == $1 }.count
        for _ in 0..<min(old.count - same, 200) { w.send(.keyPress(key: .backspace), pc.id) }
        let more = String(new.dropFirst(same))
        if !more.isEmpty { w.send(.typeText(text: more), pc.id) }
    }

    @ViewBuilder private func show(_ pc: Peer) -> some View {
        if low {
            HStack(spacing: 8) {
                next(pc)
                VStack(spacing: 8) { others(pc) }.frame(maxWidth: 280)
            }
        } else {
            next(pc)
            others(pc)
        }
    }

    private func next(_ pc: Peer) -> some View {
        Button { turn(.right, pc) } label: {
            VStack(spacing: 8) {
                Image(systemName: "chevron.forward").font(.system(size: 44, weight: .semibold))
                Text(say("Next slide")).font(.heading)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity).background(p.idle, in: RoundedRectangle(cornerRadius: 28, style: .continuous)).rim(RoundedRectangle(cornerRadius: 28, style: .continuous)).foregroundStyle(p.onIdle)
        }
        .buttonStyle(Gives())
    }

    @ViewBuilder private func others(_ pc: Peer) -> some View {
        Button(say("Slide before")) { turn(.left, pc) }.buttonStyle(PillStyle(fill: p.surface, ink: p.ink, wide: true))
        let row = low ? AnyLayout(VStackLayout(spacing: 8)) : AnyLayout(HStackLayout(spacing: 8))
        row {
            Button(say("Start the show")) { w.send(.keyPress(key: .f5), pc.id) }.buttonStyle(PillStyle(fill: p.here, ink: p.onHere, wide: true))
            Button(say("End")) { w.send(.keyPress(key: .escape), pc.id) }.buttonStyle(PillStyle(fill: p.raised, ink: p.ink, wide: true))
        }
    }

    private func turn(_ k: SpecialKey, _ pc: Peer) {
        UIImpactFeedbackGenerator(style: .medium).impactOccurred()
        w.send(.keyPress(key: k), pc.id)
    }
}

private struct Pad: UIViewRepresentable {
    let send: (Msg) -> Void

    final class Field: UIView {
        var send: (Msg) -> Void = { _ in }
        private var all = Set<UITouch>()
        private var (most, travel, drags) = (0, CGFloat(0), false)
        private var began: TimeInterval = 0
        private var rest: Timer?

        override init(frame: CGRect) {
            super.init(frame: frame)
            isMultipleTouchEnabled = true
            isAccessibilityElement = true
            accessibilityTraits = .allowsDirectInteraction
        }

        required init?(coder: NSCoder) { nil }

        override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
            if all.isEmpty {
                (most, travel, drags, began) = (0, 0, false, touches.first?.timestamp ?? 0)
                rest = .scheduledTimer(withTimeInterval: 0.32, repeats: false) { [weak self] _ in MainActor.assumeIsolated { self?.held() } }
            }
            all.formUnion(touches)
            most = max(most, all.count)
        }

        private func held() {
            guard most == 1, travel < 6, !all.isEmpty else { return }
            drags = true
            UIImpactFeedbackGenerator(style: .medium).impactOccurred()
            send(.pointerButton(button: .left, down: true))
        }

        override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
            guard !all.isEmpty else { return }
            var (x, y) = (CGFloat(0), CGFloat(0))
            for t in touches {
                let (now, was) = (t.location(in: self), t.previousLocation(in: self))
                x += now.x - was.x
                y += now.y - was.y
            }
            (x, y) = (x / CGFloat(all.count), y / CGFloat(all.count))
            let speed = hypot(x, y)
            travel += speed
            if most > 1 { return send(.scroll(dx: Float(x * 1.6), dy: Float(y * 1.6))) }
            // Slow movements are precise, fast ones cross the screen.
            let gain = min(1.1 + speed * 0.12, 3.2)
            send(.pointerMove(dx: Float(x * gain), dy: Float(y * gain)))
        }

        override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) { up(touches, true) }
        override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) { up(touches, false) }

        private func up(_ touches: Set<UITouch>, _ meant: Bool) {
            all.subtract(touches)
            guard all.isEmpty else { return }
            rest?.invalidate()
            if drags { return send(.pointerButton(button: .left, down: false)) }
            guard meant, travel < 12, (touches.first?.timestamp ?? 0) - began < 0.22 else { return }
            UISelectionFeedbackGenerator().selectionChanged()
            let b: MouseButton = most > 1 ? .right : .left
            send(.pointerButton(button: b, down: true))
            send(.pointerButton(button: b, down: false))
        }
    }

    func makeUIView(context: Context) -> Field { Field() }
    func updateUIView(_ f: Field, context: Context) { f.send = send }
}
