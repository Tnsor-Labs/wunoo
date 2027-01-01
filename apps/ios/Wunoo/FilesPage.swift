import QuickLook
import SwiftUI

/// What goes over and what came, and what there is on the other devices.
struct FilesPage: View {
    @EnvironmentObject private var w: Wunoo
    @Environment(\.palette) private var p
    @State private var asks = false
    @State private var to: String?
    @State private var shows: URL?

    var body: some View {
        if w.folder != nil { FolderPage() } else { list }
    }

    private var list: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                VStack(alignment: .leading, spacing: 12) {
                    Text(say("Send to any device")).font(.heading).accessibilityAddTraits(.isHeader)
                    if w.paired.isEmpty { Text(say("No device yet")) }
                    ForEach(w.paired) { d in
                        Button {
                            to = d.id
                            asks = true
                        } label: {
                            HStack(spacing: 12) {
                                Image(systemName: kindIcon(d.kind)).font(.system(size: 18)).frame(width: 28)
                                Text(d.name).lines(2).multilineTextAlignment(.leading)
                                Spacer()
                                Image(systemName: "arrow.up.to.line").font(.system(size: 18))
                            }
                            .font(.strong).padding(.horizontal, 16).padding(.vertical, 6).frame(minHeight: 48)
                            .background(p.onIdle.opacity(0.1), in: RoundedRectangle(cornerRadius: 18, style: .continuous)).rim(RoundedRectangle(cornerRadius: 18, style: .continuous), p.onIdle)
                        }
                        .buttonStyle(Gives())
                    }
                }
                .padding(18).slab(p.idle, p.onIdle).giving(when: $asks, to: to ?? "")
                if !w.online.isEmpty {
                    Text(say("Look through")).font(.heading).accessibilityAddTraits(.isHeader)
                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(spacing: 8) { ForEach(w.online) { d in Button(d.name) { w.browse(d.id) }.buttonStyle(PillStyle(fill: p.surface, ink: p.ink)) } }
                            .padding(.horizontal, 16)
                    }
                    // As far as the edge of the screen, where it goes on.
                    .padding(.horizontal, -16)
                }
                if !w.transfers.isEmpty {
                    HStack {
                        Text(say("Transfers")).font(.heading).accessibilityAddTraits(.isHeader)
                        Spacer()
                        if w.transfers.contains(where: \.isOver) { Button(say("Clear finished")) { w.clearTransfers() }.font(.strong).frame(minHeight: 44) }
                    }
                    ForEach(w.transfers) { t in Moves(t: t) { open(t) } }
                }
                Text(say("Files you receive are in the app Files, under Wunoo.")).font(.little).foregroundStyle(p.muted)
            }
            .padding(16).frame(maxWidth: 640).frame(maxWidth: .infinity)
        }
        .quickLookPreview($shows)
    }

    private func open(_ t: TransferUpdate) {
        guard t.direction == .incoming, t.state == .done, let f = t.saved.first else { return }
        shows = URL(fileURLWithPath: f)
    }
}

/// One transfer.
private struct Moves: View {
    @EnvironmentObject private var w: Wunoo
    @Environment(\.palette) private var p
    let t: TransferUpdate
    let open: () -> Void

    var body: some View {
        HStack(spacing: 14) {
            let there = t.direction == .outgoing
            Image(systemName: there ? "arrow.up.to.line" : "arrow.down.to.line").font(.system(size: 18, weight: .semibold))
                .frame(width: 46, height: 46).background(there ? p.there : p.here, in: RoundedRectangle(cornerRadius: 15, style: .continuous))
                .foregroundStyle(there ? p.onThere : p.onHere).accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 4) {
                Text(t.title).font(.strong).lines(1).truncationMode(.middle)
                if !t.isOver { ProgressView(value: Double(t.doneBytes), total: Double(max(t.totalBytes, t.doneBytes, 1))).tint(there ? p.there : p.here) }
                Text(word).font(.little).foregroundStyle(t.state == .failed ? p.danger : p.muted).lines(2)
            }
            if !t.isOver { Round(icon: "xmark", label: say("Cancel"), ink: p.ink) { w.cancel(t) } }
        }
        .contentShape(Rectangle()).onTapGesture(perform: open)
    }

    private var word: String {
        let who = w.nameOf(t.peer)
        switch t.state {
        case .waiting: return say("Starts when {} is back", who)
        case .active: return say("{} of {}, {}/s", amount(t.doneBytes), amount(t.totalBytes), amount(t.bytesPerSecond))
        case .paused: return say("Paused, resumes by itself")
        case .done: return t.direction == .incoming ? say("{} from {}", amount(t.totalBytes), who) : say("{} sent to {}", amount(t.totalBytes), who)
        case .failed: return t.error ?? say("It did not work")
        case .cancelled: return say("Cancelled")
        }
    }
}

/// A folder of another device.
private struct FolderPage: View {
    @EnvironmentObject private var w: Wunoo
    @Environment(\.palette) private var p
    @State private var find = ""

    var body: some View {
        let f = w.folder ?? .init(on: "", path: "", find: "")
        VStack(spacing: 0) {
            HStack(spacing: 4) {
                Round(icon: "chevron.backward", label: f.path.isEmpty && f.find.isEmpty ? say("Back to files") : say("Up one folder"), ink: p.ink) { up(f) }
                VStack(alignment: .leading, spacing: 0) {
                    Text(f.path.isEmpty ? w.nameOf(f.on) : (f.path as NSString).lastPathComponent).font(.heading).lines(1)
                    if !f.path.isEmpty { Text(say("On {}", w.nameOf(f.on))).font(.little).foregroundStyle(p.muted) }
                }
                Spacer()
            }
            .padding(.horizontal, 8)
            TextField(say("Find a file or folder"), text: $find, prompt: p.hint(say("Find a file or folder"))).submitLabel(.search).autocorrectionDisabled()
                .padding(.horizontal, 18).frame(minHeight: 46).background(p.surface, in: Capsule()).rim(Capsule()).padding(.horizontal, 16).padding(.vertical, 8)
                .task(id: find) {
                    // Not for each letter.
                    try? await Task.sleep(for: .milliseconds(300))
                    if !Task.isCancelled, find != w.folder?.find, let f = w.folder { w.browse(f.on, f.path, find: find) }
                }
            if let why = f.problem { note(why) } else if let all = f.entries {
                if all.isEmpty { note(f.find.isEmpty ? say("This folder is empty.") : say("No file or folder has “{}” in its name.", f.find)) } else {
                    List {
                        ForEach(all, id: \.name) { e in row(f, e) }.listRowBackground(p.ground).listRowSeparatorTint(p.line)
                        if f.more { Text(say("There is more like this. Add a word to narrow it down.")).font(.little).listRowBackground(p.ground) }
                    }
                    .listStyle(.plain).scrollContentBackground(.hidden).scrollDismissesKeyboard(.immediately)
                }
            } else {
                ProgressView().frame(maxHeight: .infinity)
            }
        }
        .onChange(of: f.path) { _ in find = "" }
    }

    private func note(_ t: String) -> some View { Text(t).foregroundStyle(p.muted).multilineTextAlignment(.center).padding(32).frame(maxHeight: .infinity) }

    private func up(_ f: Wunoo.Folder) {
        if !f.find.isEmpty {
            find = ""
            w.browse(f.on, f.path)
        } else if f.path.isEmpty { w.stopBrowsing() } else {
            w.browse(f.on, f.path.contains("/") ? (f.path as NSString).deletingLastPathComponent : "")
        }
    }

    private func row(_ f: Wunoo.Folder, _ e: Entry) -> some View {
        Button { e.folder ? w.browse(f.on, f.full(e)) : w.fetch(e) } label: {
            HStack(spacing: 14) {
                Group {
                    if let d = f.previews[f.full(e)] ?? nil, let i = UIImage(data: d) { Image(uiImage: i).resizable().aspectRatio(contentMode: .fill) } else {
                        Image(systemName: e.folder ? "folder.fill" : "doc").foregroundStyle(e.folder ? p.onThere : p.ink).frame(maxWidth: .infinity, maxHeight: .infinity)
                            .background(e.folder ? p.there : p.surface)
                    }
                }
                .frame(width: 44, height: 44).clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                VStack(alignment: .leading, spacing: 2) {
                    Text((e.name as NSString).lastPathComponent).font(.strong).lines(1).truncationMode(.middle)
                    if !e.folder { Text(amount(e.size)).font(.little).foregroundStyle(p.muted) }
                }
                Spacer(minLength: 0)
                Image(systemName: e.folder ? "chevron.forward" : "arrow.down.to.line").foregroundStyle(p.muted)
            }
            .contentShape(Rectangle())
        }
        .accessibilityLabel(e.folder ? (e.name as NSString).lastPathComponent : say("Get a copy of {}", (e.name as NSString).lastPathComponent))
        .onAppear { w.preview(e) }
    }
}
