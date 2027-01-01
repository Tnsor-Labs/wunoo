import SwiftUI

/// What comes in on the other devices, and can be answered here. It is only in memory: nothing of it is kept.
@MainActor final class News: ObservableObject {
    struct Chat: Identifiable {
        let peer: String
        var news: Notification
        /// Written here, and not said by that device yet.
        var sending: [String] = []
        var lost: String?
        /// Nobody has looked at it here since it changed.
        var new = false

        var id: String { peer + "|" + news.key }
        var reply: NotificationAction? { news.actions.first { $0.reply } }
        var lines: [ChatLine] { news.conversation.isEmpty ? [ChatLine(sender: news.title, text: news.text, timeMs: news.timeMs)] : news.conversation }
        var last: String { sending.last ?? lines.last?.text ?? "" }
    }

    @Published private(set) var chats: [Chat] = []
    @AppStorage("news") private(set) var on = false
    /// The one that is open.
    @Published var open: String? { didSet { look() } }

    var new: Int { chats.filter(\.new).count }

    func set(_ to: Bool) {
        on = to
        Wunoo.shared.online.forEach { Wunoo.shared.send(.newsAsk(on: to), $0.id) }
        if !to { chats = [] }
    }

    private func look() { if let i = chats.firstIndex(where: { $0.id == open }) { chats[i].new = false } }

    func connected(_ peer: String) {
        guard on else { return }
        Wunoo.shared.send(.newsAsk(on: true), peer)
        // It says again what is still there. What it does not is gone.
        let before = Set(chats.filter { $0.peer == peer }.map(\.id))
        told = told.filter { !$0.hasPrefix(peer + "|") }
        Task {
            try? await Task.sleep(for: .seconds(10))
            guard Wunoo.shared.online.contains(where: { $0.id == peer }) else { return }
            withAnimation { chats.removeAll { before.contains($0.id) && !told.contains($0.id) } }
        }
    }

    private var told = Set<String>()

    func disconnected(_ peer: String) {
        for i in chats.indices where chats[i].peer == peer && !chats[i].sending.isEmpty {
            chats[i].lost = chats[i].sending.removeFirst()
            chats[i].sending = []
        }
    }

    func unpaired(_ left: [Peer]) { chats.removeAll { c in !left.contains { $0.id == c.peer } } }

    /// Returns whether somebody should hear of it.
    func posted(_ peer: String, _ n: Notification) -> Bool {
        // On a phone much is only there to be there. And calls are told apart from this.
        guard on, !n.isCall else { return false }
        let id = peer + "|" + n.key
        told.insert(id)
        let i = chats.firstIndex { $0.id == id }
        guard i != nil || !n.silent || !n.conversation.isEmpty || n.actions.contains(where: \.reply) else { return false }
        var c = i.map { chats[$0] } ?? Chat(peer: peer, news: n)
        let said = c.lines.map(\.text)
        let fresh = i == nil || c.lines.count != max(n.conversation.count, 1) || c.last != (n.conversation.last?.text ?? n.text)
        c.news = n
        let lines = c.lines
        c.sending.removeAll { t in lines.contains { $0.sender == nil && $0.text == t } && !said.contains(t) }
        // Nobody has to be told what they wrote themselves.
        let theirs = c.lines.last?.sender != nil
        if fresh && theirs && open != id { c.new = true }
        withAnimation(.spring(response: 0.35, dampingFraction: 0.85)) {
            if let i { chats[i] = c } else { chats.append(c) }
            chats.sort { $0.news.timeMs > $1.news.timeMs }
            if chats.count > 100 { chats.removeLast(chats.count - 100) }
        }
        return fresh && theirs && !n.silent
    }

    func removed(_ peer: String, _ key: String) {
        // It is gone there because it was read, but whoever reads it here is not done yet.
        if open == peer + "|" + key { return }
        withAnimation { chats.removeAll { $0.id == peer + "|" + key } }
    }

    func answer(_ c: Chat, _ text: String) {
        guard let a = c.reply, let i = chats.firstIndex(where: { $0.id == c.id }) else { return }
        chats[i].lost = nil
        if Wunoo.shared.trySend(.notificationAct(key: c.news.key, action: a.id, text: text), c.peer) { chats[i].sending.append(text) } else { chats[i].lost = text }
    }

    func answered(_ peer: String, _ key: String, _ text: String, _ ok: Bool) {
        guard let i = chats.firstIndex(where: { $0.id == peer + "|" + key }), let at = chats[i].sending.firstIndex(of: text) else { return }
        if ok {
            // It stays to be seen, also where the other app does not say it again.
            if !chats[i].lines.contains(where: { $0.sender == nil && $0.text == text }) {
                chats[i].news.conversation = chats[i].lines + [ChatLine(sender: nil, text: text, timeMs: UInt64(Date().timeIntervalSince1970 * 1000))]
            }
            chats[i].sending.remove(at: at)
        } else { chats[i].lost = chats[i].sending.remove(at: at) }
    }

    func dismiss(_ c: Chat) {
        Wunoo.shared.send(.notificationDismiss(key: c.news.key), c.peer)
        withAnimation { chats.removeAll { $0.id == c.id } }
    }
}

#if DEBUG
extension News {
    func pretend() {
        on = true
        func one(_ key: String, _ app: String, _ title: String, _ all: [(String?, String)], _ ago: Double) -> Chat {
            let t = UInt64((Date().timeIntervalSince1970 - ago) * 1000)
            return Chat(peer: "a", news: Notification(
                key: key, appId: "", app: app, chatId: key, title: title, text: all.last?.1 ?? "", timeMs: t, silent: false, isCall: false,
                actions: [NotificationAction(id: "1", title: "Reply", reply: true)], conversation: all.map { ChatLine(sender: $0.0, text: $0.1, timeMs: t) }, icon: nil
            ))
        }
        chats = [
            one("1", "WhatsApp", "Marta", [("Marta", "Are you coming to the harbour?"), (nil, "On my way"), ("Marta", "Bring the long lens, the light is good today")], 60),
            one("2", "Signal", "Climbing on Friday", [("Joel", "Who has the rope?"), ("Ines", "I do")], 4000),
        ]
        chats[0].new = true
        if ProcessInfo.processInfo.environment["WUNOO_CHAT"] != nil {
            open = chats[0].id
            (chats[0].sending, chats[0].lost) = (["It is in the bag"], "And the tripod?")
        }
    }
}
#endif

struct MessagesPage: View {
    @EnvironmentObject private var w: Wunoo
    @ObservedObject private var news = Wunoo.shared.news
    @Environment(\.palette) private var p
    @Environment(\.horizontalSizeClass) private var wide
    @Environment(\.dynamicTypeSize) private var letters

    var body: some View {
        if !news.on { off } else if news.chats.isEmpty { empty } else if wide == .regular {
            HStack(spacing: 0) {
                list.frame(width: 340)
                if let c = open { ChatView(chat: c, back: nil).id(c.id) } else { Color.clear }
            }
        } else if let c = open { ChatView(chat: c) { news.open = nil }.id(c.id).transition(.move(edge: .trailing)) } else { list }
    }

    private var open: News.Chat? { news.chats.first { $0.id == news.open } }

    private var off: some View {
        note(say("Messages of your other phones"), say("Read them here, and answer. They stay on that phone, and nothing of them is kept here.")) {
            Button(say("Show")) { withAnimation { news.set(true) } }.buttonStyle(PillStyle(fill: p.here, ink: p.onHere))
        }
    }

    private var empty: some View {
        note(say("No messages"), w.online.isEmpty ? say("None of your devices is reachable right now.") : say("What comes in on your other devices is shown here.")) {
            Button(say("Turn off")) { withAnimation { news.set(false) } }.buttonStyle(PillStyle(fill: p.raised, ink: p.ink))
        }
    }

    private func note(_ title: String, _ text: String, @ViewBuilder _ does: () -> some View) -> some View {
        VStack(spacing: 10) {
            Text(title).font(.heading)
            Text(text).foregroundStyle(p.muted)
            does().padding(.top, 8)
        }
        .multilineTextAlignment(.center).padding(32).frame(maxWidth: 480)
    }

    private var list: some View {
        List {
            ForEach(news.chats) { c in
                Button { withAnimation(.spring(response: 0.35, dampingFraction: 0.9)) { news.open = c.id } } label: { row(c) }
                    .listRowBackground(RoundedRectangle(cornerRadius: 20, style: .continuous).fill(c.id == news.open ? p.surface : .clear).padding(.horizontal, 8))
                    .listRowSeparator(.hidden)
                    .swipeActions { Button(say("Dismiss"), role: .destructive) { news.dismiss(c) } }
            }
        }
        .listStyle(.plain).scrollContentBackground(.hidden)
    }

    private func row(_ c: News.Chat) -> some View {
        // With very large letters a name needs all of the width, or it breaks within a word.
        let large = letters.isAccessibilitySize
        let line = large ? AnyLayout(VStackLayout(alignment: .leading, spacing: 2)) : AnyLayout(HStackLayout())
        return HStack(alignment: large ? .top : .center, spacing: 14) {
            Face(chat: c, side: 48)
            VStack(alignment: .leading, spacing: 2) {
                line {
                    Text(c.news.title).font(.strong).lines(1)
                    if !large { Spacer(minLength: 8) }
                    Text(Date(timeIntervalSince1970: Double(c.news.timeMs) / 1000), style: .time).font(.little).foregroundStyle(p.muted)
                }
                HStack(spacing: 8) {
                    Text(c.lost.map { say("Not sent") + ": " + $0 } ?? c.last).font(c.new ? .strong : .plain).foregroundStyle(c.lost != nil ? p.danger : c.new ? p.ink : p.muted).lines(2)
                    Spacer(minLength: 0)
                    if c.new { Circle().fill(p.mark).frame(width: 10, height: 10).accessibilityLabel(say("New")) }
                }
                Text(say("{} on {}", c.news.app, w.nameOf(c.peer))).font(.little).foregroundStyle(p.muted).lines(1)
            }
        }
        .padding(.vertical, 4).contentShape(Rectangle())
    }
}

private struct Face: View {
    @Environment(\.palette) private var p
    let chat: News.Chat
    let side: CGFloat

    var body: some View {
        Group {
            if let i = chat.news.icon.flatMap(UIImage.init(data:)) { Image(uiImage: i).resizable().aspectRatio(contentMode: .fill) } else {
                Text(chat.news.title.prefix(1).uppercased()).font(.heading).dynamicTypeSize(...DynamicTypeSize.xxxLarge).frame(maxWidth: .infinity, maxHeight: .infinity).background(p.idle).foregroundStyle(p.onIdle)
            }
        }
        .frame(width: side, height: side).clipShape(Circle()).accessibilityHidden(true)
    }
}

private struct ChatView: View {
    @EnvironmentObject private var w: Wunoo
    @Environment(\.palette) private var p
    let chat: News.Chat
    let back: (() -> Void)?
    @State private var text = ""

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                if let back { Round(icon: "chevron.backward", label: say("Back"), ink: p.ink) { withAnimation(.spring(response: 0.35, dampingFraction: 0.9), back) } }
                Face(chat: chat, side: 40)
                VStack(alignment: .leading, spacing: 0) {
                    Text(chat.news.title).font(.strong).lines(1)
                    Text(say("{} on {}", chat.news.app, w.nameOf(chat.peer))).font(.little).foregroundStyle(p.muted).lines(1)
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 8).padding(.vertical, 6)
            ScrollViewReader { r in
                ScrollView {
                    LazyVStack(spacing: 6) {
                        ForEach(Array(chat.lines.enumerated()), id: \.offset) { _, l in bubble(l.text, l.sender) }
                        // Counted down from -1: with a number that a line above has too, there is only a gap.
                        ForEach(chat.sending.enumerated().map { (-1 - $0.offset, $0.element) }, id: \.0) { _, t in bubble(t, nil, p.hereWords) }
                        if let lost = chat.lost {
                            VStack(alignment: .trailing, spacing: 4) {
                                bubble(lost, nil, p.danger)
                                Button(say("Not sent") + ". " + say("Send again")) { w.news.answer(chat, lost) }.font(.little).foregroundStyle(p.danger).frame(minHeight: 44)
                            }
                        }
                        Color.clear.frame(height: 1).id("end")
                    }
                    .padding(12)
                }
                .scrollDismissesKeyboard(.interactively)
                .onAppear { r.scrollTo("end", anchor: .bottom) }
                .onChange(of: chat.lines.count + chat.sending.count) { _ in withAnimation { r.scrollTo("end", anchor: .bottom) } }
            }
            if chat.reply != nil {
                HStack(alignment: .bottom, spacing: 8) {
                    TextField(say("Message"), text: $text, prompt: p.hint(say("Message")), axis: .vertical).lineLimit(1...5)
                        .padding(.horizontal, 18).padding(.vertical, 12).background(p.surface, in: RoundedRectangle(cornerRadius: 24, style: .continuous)).rim(RoundedRectangle(cornerRadius: 24, style: .continuous))
                    Round(icon: "arrow.up", label: say("Send"), ink: p.onHere, solid: p.here) {
                        w.news.answer(chat, text.trimmingCharacters(in: .whitespacesAndNewlines))
                        text = ""
                    }
                    .disabled(text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
                .padding(12)
            }
        }
    }

    /// What was written here has the colour of this device, what came the one of the others.
    /// `edge`: it is not there yet, so it is only an outline, which is filled once it is.
    private func bubble(_ t: String, _ who: String?, _ edge: Color? = nil) -> some View {
        let shape = RoundedRectangle(cornerRadius: 20, style: .continuous)
        return VStack(alignment: .leading, spacing: 2) {
            if let who, who != chat.news.title { Text(who).font(.little.weight(.semibold)) }
            Text(t).textSelection(.enabled)
        }
        .padding(.horizontal, 16).padding(.vertical, 10)
        .background(edge != nil ? p.surface : who == nil ? p.here : p.idle, in: shape)
        .rim(shape).overlay { if let edge { shape.strokeBorder(edge, lineWidth: 2) } }
        .foregroundStyle(edge != nil ? p.ink : who == nil ? p.onHere : p.onIdle)
        .frame(maxWidth: 520, alignment: who == nil ? .trailing : .leading)
        .frame(maxWidth: .infinity, alignment: who == nil ? .trailing : .leading)
        .padding(who == nil ? .leading : .trailing, 40)
    }
}

/// Somebody calls on another phone.
struct CallCard: View {
    @EnvironmentObject private var w: Wunoo
    @Environment(\.palette) private var p
    let on: String
    let call: Wunoo.Call

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 14) {
                if let i = call.photo.flatMap(UIImage.init(data:)) { Image(uiImage: i).resizable().aspectRatio(contentMode: .fill).frame(width: 46, height: 46).clipShape(Circle()) } else {
                    Image(systemName: "phone.fill").font(.system(size: 20)).frame(width: 46, height: 46)
                }
                VStack(alignment: .leading, spacing: 0) {
                    Text(call.rings ? say("{} is calling", call.who) : call.who).font(.heading).lines(1)
                    Text(call.app.isEmpty ? say("On {}", w.nameOf(on)) : say("{} on {}", call.app, w.nameOf(on))).font(.little).lines(1)
                }
            }
            HStack(spacing: 8) {
                if call.rings {
                    Button(say("Answer there")) { w.trySend(.callAnswer, on) }.buttonStyle(PillStyle(fill: p.onThere, ink: p.there, wide: true))
                    Round(icon: "bell.slash", label: say("Silence"), ink: p.onThere) { w.trySend(.callSilence, on) }
                }
                Button(call.rings ? say("Decline") : say("Hang up")) { w.trySend(.callEnd, on) }.buttonStyle(PillStyle(fill: p.onThere.opacity(0.14), ink: p.onThere, wide: true))
            }
        }
        .padding(16).slab(p.there, p.onThere)
    }
}
