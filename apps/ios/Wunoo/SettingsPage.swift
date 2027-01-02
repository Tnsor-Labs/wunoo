import SwiftUI
import UserNotifications

struct SettingsPage: View {
    @EnvironmentObject private var w: Wunoo
    @Environment(\.palette) private var p
    @Environment(\.dynamicTypeSize) private var letters
    @State private var name = ""
    @State private var goes: Peer?
    @State private var alerts = false

    var body: some View {
        // With such letters a name and a button beside each other would both be broken in two.
        let large = letters.isAccessibilitySize
        NavigationStack {
            Form {
                Section {
                    TextField(say("Name"), text: $name, prompt: p.hint(say("Name"))).submitLabel(.done).onSubmit { w.rename(name) }
                } header: { Head(say("This {}'s name", mine)) }
                .listRowBackground(p.surface)
                Section {
                    ForEach(w.paired) { d in
                        // As on its card: the name opens what else there is.
                        Menu {
                            if d.isOnline { Button { w.ring(d.id) } label: { Label(say("Ring"), systemImage: "bell") } }
                            Button(role: .destructive) { goes = d } label: { Label(say("Remove"), systemImage: "xmark") }
                        } label: {
                            HStack(spacing: 14) {
                                Image(systemName: kindIcon(d.kind)).frame(width: large ? 56 : 28)
                                VStack(alignment: .leading) {
                                    Text(d.name).font(.strong).multilineTextAlignment(.leading)
                                    Text(d.outside ? say("Connected through the internet") : d.isOnline ? say("Connected") : say("Out of reach")).font(.little).foregroundStyle(p.muted)
                                }
                                .frame(maxWidth: .infinity, alignment: .leading)
                                Image(systemName: "ellipsis").font(.system(size: 17, weight: .semibold))
                            }
                            .foregroundStyle(p.ink).contentShape(Rectangle())
                        }
                        .accessibilityLabel("\(d.name), \(d.outside ? say("Connected through the internet") : d.isOnline ? say("Connected") : say("Out of reach"))")
                        .accessibilityHint(say("More for {}", d.name))
                    }
                    NavigationLink(say("Pair another device")) { Paper { PairPage(another: true) } }.font(.strong)
                } header: { Head(say("Devices")) }
                .listRowBackground(p.surface)
                Section {
                    Toggle(say("Paste what you copy elsewhere"), isOn: $w.takesClipboard)
                    Toggle(isOn: $w.showsFiles) {
                        VStack(alignment: .leading) {
                            Text(say("Files"))
                            Text(say("Look through the files of Wunoo on this {} from your other devices, and get them there.", mine)).font(.little).foregroundStyle(p.muted)
                        }
                    }
                    Toggle(isOn: $w.fromAnywhere) {
                        VStack(alignment: .leading) {
                            Text(say("Reach them from anywhere"))
                            Text(say("Goes on through the internet when you are not at home, if a computer there has the same switch on. The two find each other in a public directory, and only they can read what it says there. Uses mobile data, and a little more of the battery.")).font(.little).foregroundStyle(p.muted)
                        }
                    }
                    if UIDevice.current.userInterfaceIdiom == .pad || !w.photosFirst {
                        Toggle(isOn: $w.photosFirst) {
                            VStack(alignment: .leading) {
                                Text(say("Photos on the first page"))
                                Text(say("The latest ones of your other phones stand there, below what plays.")).font(.little).foregroundStyle(p.muted)
                            }
                        }
                    }
                    Toggle(isOn: $w.coverColours) {
                        VStack(alignment: .leading) {
                            Text(say("Colors from the cover"))
                            Text(say("What plays gives its color to the card, instead of blue for this {} and yellow for other devices.", mine)).font(.little).foregroundStyle(p.muted)
                        }
                    }
                    Toggle(isOn: Binding(get: { alerts }, set: { $0 ? allow() : settings() })) {
                        VStack(alignment: .leading) {
                            Text(say("Show alerts"))
                            Text(say("Tells you about arriving files and videos.")).font(.little).foregroundStyle(p.muted)
                        }
                    }
                }
                .listRowBackground(p.surface).tint(p.here)
                Section {
                    Text(say("iOS stops this app soon after you leave it. It connects again as soon as you are back.")).font(.little).foregroundStyle(p.muted)
                }
                .listRowBackground(Color.clear)
            }
            // On an iPad a switch would be far from what it is for.
            .frame(maxWidth: 760).frame(maxWidth: .infinity)
            .scrollContentBackground(.hidden).background(p.ground).scrollDismissesKeyboard(.interactively)
            .toolbar(.hidden, for: .navigationBar)
        }
        .onAppear { name = w.name }
        .task { alerts = await UNUserNotificationCenter.current().notificationSettings().authorizationStatus == .authorized }
        .confirmationDialog(goes.map { say("Remove {}?", $0.name) } ?? "", isPresented: Binding(get: { goes != nil }, set: { if !$0 { goes = nil } }), titleVisibility: .visible, presenting: goes) { d in
            Button(say("Remove"), role: .destructive) { w.remove(d) }
        }
    }

    private func allow() {
        Task {
            alerts = (try? await UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound])) == true
            if !alerts { settings() }
        }
    }

    /// Only there can it be changed once it was answered.
    private func settings() { if let u = URL(string: UIApplication.openSettingsURLString) { UIApplication.shared.open(u) } }
}

/// Above a group of settings. iOS would write it in capitals.
private struct Head: View {
    @Environment(\.palette) private var p
    let text: String

    init(_ text: String) { self.text = text }

    var body: some View { Text(text).font(.strong).foregroundStyle(p.ink).textCase(nil) }
}
