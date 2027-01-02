import AVFoundation
import CoreImage.CIFilterBuiltins
import SwiftUI

/// The first page, and the way to one more device.
struct PairPage: View {
    @EnvironmentObject private var w: Wunoo
    @Environment(\.palette) private var p
    @Environment(\.horizontalSizeClass) private var wide
    @Environment(\.verticalSizeClass) private var high
    @Environment(\.dynamicTypeSize) private var letters
    @State private var scans = false
    /// Its own code, for another one to scan.
    @State private var shows = ProcessInfo.processInfo.environment["WUNOO_PRETEND"] == "code"
    @State private var typed = ""
    /// With an address or a link, for those who want that.
    @State private var types = false
    /// Not the first one.
    private let another: Bool

    init(another: Bool = false) { self.another = another }

    var body: some View {
        ScrollView {
            // With very large letters there is no room beside it. A phone on its side has room there, and none below.
            let low = high == .compact
            let two = (wide == .regular || low) && !letters.isAccessibilitySize
            VStack(alignment: .leading, spacing: 16) {
                Text(another ? say("Pair another device") : say("All your devices, together as one")).font(.display).accessibilityAddTraits(.isHeader)
                // With very large letters it would push away what there is to press, and a code needs the room as well.
                if !another && !letters.isAccessibilitySize && !shows {
                    Text(say("Go on with a video, answer a message, take a call or send a file on whichever of them is in front of you. They talk to each other directly, without a cloud.")).foregroundStyle(p.muted).frame(maxWidth: 640, alignment: .leading)
                }
                if two {
                    HStack(alignment: .top, spacing: 32) {
                        VStack(alignment: .leading, spacing: 12) {
                            OwnCode(side: low ? 200 : 320)
                            Text(say("Scan with your phone")).font(.heading).padding(.top, 8).accessibilityAddTraits(.isHeader)
                            Text(say("Open Wunoo on the phone and point it at this code. It joins all the devices you already have.")).foregroundStyle(p.muted)
                        }
                        .padding(low ? 16 : 24).slab(p.surface, p.ink)
                        VStack(alignment: .leading, spacing: 16) {
                            around
                            lens(beside: true, high: low ? 140 : 240)
                            rest
                        }
                    }
                } else {
                    around
                    if shows {
                        Text(say("Open Wunoo on the other device, choose “Scan the code” and point it at this one. It joins all the devices you already have.")).foregroundStyle(p.muted)
                        OwnCode()
                        Button(say("Scan the code")) { scan() }.buttonStyle(PillStyle(fill: p.surface, ink: p.ink, wide: true))
                        news
                    } else { lens(beside: false, high: scans ? 300 : letters.isAccessibilitySize ? 240 : 180) }
                    rest
                }
            }
            .padding(20).frame(maxWidth: two ? 960 : 560).frame(maxWidth: .infinity)
        }
        .scrollDismissesKeyboard(.interactively)
    }

    @ViewBuilder private func lens(beside: Bool, high: CGFloat) -> some View {
        Text(say("On a computer, Wunoo shows a code: point this {} at it. Another phone appears here once Wunoo is open on both.", mine)).foregroundStyle(p.muted)
        ZStack {
            RoundedRectangle(cornerRadius: 28, style: .continuous).fill(p.here)
            if scans { Scanner { scans = false; w.pair(with: $0) }.clipShape(RoundedRectangle(cornerRadius: 28, style: .continuous)) } else {
                VStack(spacing: 12) {
                    Button(say("Scan the code")) { scan() }.buttonStyle(PillStyle(fill: p.mark, ink: p.onMark))
                    // Two phones need no computer for it: one shows a code, and the other one scans it.
                    if !beside { Button(say("Show my code")) { shows = true }.buttonStyle(PillStyle(fill: p.surface, ink: p.ink)) }
                }
                .padding(16)
            }
        }
        .frame(height: high)
        news
    }

    @ViewBuilder private var news: some View {
        if w.pairing && w.code == nil {
            HStack(spacing: 12) { ProgressView(); Text(say("Pairing…")).font(.strong) }
        }
        if let e = w.pairError { Text(e).foregroundStyle(p.danger) }
    }

    /// The quickest way, so it comes before the code. The others are yellow, here as everywhere.
    @ViewBuilder private var around: some View {
        if !w.nearby.isEmpty {
            Text(say("On this network")).font(.heading).accessibilityAddTraits(.isHeader)
            ForEach(w.nearby) { d in
                Button { w.pair(d) } label: {
                    HStack(spacing: 14) {
                        Image(systemName: kindIcon(d.kind)).font(.system(size: 20, weight: .medium)).frame(width: 28)
                        Text(d.name).font(.strong)
                        Spacer()
                        Text(say("Pair")).font(.strong)
                    }
                    .padding(18).slab(p.mark, p.onMark)
                }
                .buttonStyle(Gives())
            }
        }
    }

    @ViewBuilder private var rest: some View {
        if types {
            Text(say("No camera, or nothing found? Enter the other device's address or link.")).foregroundStyle(p.muted)
            HStack(spacing: 8) {
                TextField("192.168.1.20", text: $typed, prompt: p.hint("192.168.1.20")).keyboardType(.URL).textInputAutocapitalization(.never).autocorrectionDisabled()
                    .padding(.horizontal, 18).frame(minHeight: 48).background(p.surface, in: Capsule()).rim(Capsule()).onSubmit(connect)
                Button(say("Connect"), action: connect).buttonStyle(PillStyle(fill: p.here, ink: p.onHere)).disabled(typed.isEmpty)
            }
        } else {
            Button(say("Enter an address"), systemImage: "keyboard") { types = true }.buttonStyle(PillStyle(fill: p.surface, ink: p.ink))
        }
    }

    private func connect() { if !typed.isEmpty { w.pair(with: typed) } }

    private func scan() {
        shows = false
        AVCaptureDevice.requestAccess(for: .video) { ok in
            DispatchQueue.main.async {
                if ok && AVCaptureDevice.default(for: .video) != nil { scans = true } else { w.pairError = say("Allow the camera for Wunoo in the settings of this {}, or enter the link.", mine) }
            }
        }
    }
}

/// What another device scans to be paired with this one. It is good for ten minutes, and only while it is seen.
private struct OwnCode: View {
    var side: CGFloat = 320
    @EnvironmentObject private var w: Wunoo
    @Environment(\.scenePhase) private var phase
    @State private var dots: UIImage?

    var body: some View {
        ZStack {
            // Always dark on white, as many cameras read no other.
            RoundedRectangle(cornerRadius: 28, style: .continuous).fill(.white)
            if let dots { Image(uiImage: dots).interpolation(.none).resizable().scaledToFit().padding(side < 300 ? 18 : 28) } else {
                // An empty field would look as if there were nothing to wait for. It is white in the dark, too.
                ProgressView().controlSize(.large).tint(.black)
            }
        }
        .aspectRatio(1, contentMode: .fit).frame(maxWidth: side).frame(maxWidth: .infinity)
        .accessibilityElement().accessibilityLabel(say("The code for the other phone")).accessibilityAddTraits(.isImage)
        .task(id: phase == .background) {
            guard phase != .background else { return dots = nil }
            while !Task.isCancelled {
                dots = w.ownLink().flatMap(drawn)
                #if DEBUG
                if Wunoo.pretends && dots != nil { FileHandle.standardError.write(Data("drawn\n".utf8)) }
                #endif
                // Right after the start there is none yet.
                try? await Task.sleep(for: .seconds(dots == nil ? 0.3 : 9 * 60))
            }
        }
        .onDisappear { w.closeLink() }
    }

    private func drawn(_ link: String) -> UIImage? {
        let f = CIFilter.qrCodeGenerator()
        f.message = Data(link.utf8)
        f.correctionLevel = "M"
        guard let o = f.outputImage, let i = CIContext().createCGImage(o, from: o.extent) else { return nil }
        return UIImage(cgImage: i)
    }
}

/// The same code on both devices says that nobody is in between.
struct CodeSheet: View {
    @EnvironmentObject private var w: Wunoo
    @Environment(\.palette) private var p
    private let code: Wunoo.Code

    init(code: Wunoo.Code) { self.code = code }

    var body: some View {
        VStack(spacing: 16) {
            Text(say("Does {} show the same number?", code.name)).font(.heading).multilineTextAlignment(.center)
            Text(code.code).font(.custom("FamiljenGrotesk-Bold", size: 52, relativeTo: .largeTitle)).monospacedDigit()
                .minimumScaleFactor(0.5).lineLimit(1).accessibilityLabel(code.code.map(String.init).joined(separator: " "))
            // It may have changed since the sheet came up.
            if w.code?.waits == true { Text(say("Now confirm on {}.", code.name)).foregroundStyle(p.muted) } else {
                Button(say("They match")) { w.confirm(true) }.buttonStyle(PillStyle(fill: p.here, ink: p.onHere, wide: true))
            }
            Button(w.code?.waits == true ? say("Cancel") : say("They don't")) { w.confirm(false) }.buttonStyle(PillStyle(fill: p.raised, ink: p.ink, wide: true))
        }
        .padding(24).frame(maxWidth: .infinity, maxHeight: .infinity).background(p.ground.ignoresSafeArea()).presentationDetents([.height(340), .medium])
    }
}

extension Wunoo.Code: Identifiable { var id: String { peer + code } }

/// The camera, until it sees a code of Wunoo.
private struct Scanner: UIViewRepresentable {
    let found: (String) -> Void

    final class Lens: UIView, AVCaptureMetadataOutputObjectsDelegate {
        private let session = AVCaptureSession()
        private var found: ((String) -> Void)?
        override class var layerClass: AnyClass { AVCaptureVideoPreviewLayer.self }

        init(_ found: @escaping (String) -> Void) {
            self.found = found
            super.init(frame: .zero)
            let output = AVCaptureMetadataOutput()
            guard let camera = AVCaptureDevice.default(for: .video), let input = try? AVCaptureDeviceInput(device: camera),
                  session.canAddInput(input), session.canAddOutput(output) else { return }
            session.addInput(input)
            session.addOutput(output)
            output.setMetadataObjectsDelegate(self, queue: .main)
            output.metadataObjectTypes = [.qr]
            let preview = layer as? AVCaptureVideoPreviewLayer
            preview?.session = session
            preview?.videoGravity = .resizeAspectFill
            DispatchQueue.global(qos: .userInitiated).async { [session] in session.startRunning() }
        }

        required init?(coder: NSCoder) { nil }

        func stop() { DispatchQueue.global().async { [session] in session.stopRunning() } }

        func metadataOutput(_ output: AVCaptureMetadataOutput, didOutput all: [AVMetadataObject], from connection: AVCaptureConnection) {
            guard let link = all.lazy.compactMap({ ($0 as? AVMetadataMachineReadableCodeObject)?.stringValue }).first(where: { $0.hasPrefix("wunoo:") }) else { return }
            found?(link)
            found = nil
        }
    }

    func makeUIView(context: Context) -> Lens { Lens(found) }
    func updateUIView(_ v: Lens, context: Context) {}
    static func dismantleUIView(_ v: Lens, coordinator: ()) { v.stop() }
}
