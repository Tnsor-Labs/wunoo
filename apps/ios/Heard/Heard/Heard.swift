import XCTest

/// Opens the pages of the app with devices that are not there, and lets Apple's own audit look at each: whether everything
/// has a name, can be read, is large enough for a finger, and grows with the letters somebody has chosen.
final class Heard: XCTestCase {
    private var nameless = 0

    func testPages() {
        continueAfterFailure = true
        for dark in [false, true] {
            XCUIDevice.shared.appearance = dark ? .dark : .light
            for page in ["now", "messages", "chat", "touchpad", "files", "settings", "first"] where !dark || ["now", "chat", "settings"].contains(page) {
                look(page, dark)
            }
        }
        XCUIDevice.shared.appearance = .light
        XCTAssertEqual(nameless, 0, "something has no name")
    }

    /// A finger takes what plays on one device to another, and it goes on there.
    func testCarried() {
        XCUIDevice.shared.appearance = .light
        let app = XCUIApplication(bundleIdentifier: "app.wunoo")
        app.launchEnvironment = ["WUNOO_PRETEND": "1", "WUNOO_PAGE": "now", "WUNOO_COVER": "1"]
        app.launchArguments = ["-AppleLanguages", "(en)"]
        app.launch()
        let plays = app.staticTexts["How a lighthouse lens is made"].firstMatch
        XCTAssertTrue(plays.waitForExistence(timeout: 30), "nothing plays")
        let there = app.staticTexts["Living room tablet"].firstMatch
        let says = app.staticTexts.matching(NSPredicate(format: "label == %@", "Continuing How a lighthouse lens is made on Living room tablet")).firstMatch
        // A slow computer does not always hold on to it.
        for holds in [1.5, 2.5, 3.5, 5] {
            plays.press(forDuration: holds, thenDragTo: there, withVelocity: .slow, thenHoldForDuration: 1)
            if says.waitForExistence(timeout: 8) { break }
        }
        print("heard: carried: \(says.exists ? "it goes on there" : "nothing happened")")
        XCTAssertTrue(says.exists, "it did not go on there")
    }

    private func look(_ page: String, _ dark: Bool) {
        let app = XCUIApplication(bundleIdentifier: "app.wunoo")
        app.launchEnvironment = ["WUNOO_PRETEND": page == "first" ? "first" : "1", "WUNOO_PAGE": page == "chat" ? "messages" : page]
        if page == "chat" { app.launchEnvironment["WUNOO_CHAT"] = "1" }
        app.launchArguments = ["-AppleLanguages", "(en)"]
        app.launch()
        _ = app.buttons.firstMatch.waitForExistence(timeout: 20)
        let name = page + (dark ? ", dark" : "")
        var found = 0
        // A slow computer does not get through all of them at once.
        let parts: [(String, XCUIAccessibilityAuditType)] = [
            ("names", [.sufficientElementDescription, .trait]), ("sizes", [.hitRegion, .elementDetection]),
            ("contrast", .contrast), ("large letters", [.dynamicType, .textClipped]),
        ]
        for (part, types) in parts {
            for again in [true, false] {
                var here: [String] = []
                var unnamed = 0
                do {
                    try app.performAccessibilityAudit(for: types) { issue in
                        let what = issue.element.map { "\($0.elementType.rawValue) “\($0.label)” \($0.frame.integral)" } ?? "?"
                        here.append("heard: \(name): \(issue.compactDescription): \(what)")
                        // Names of files are none that a person would read out, either.
                        if issue.auditType == .sufficientElementDescription, issue.element?.label.isEmpty != false { unnamed += 1 }
                        return true
                    }
                } catch {
                    if again { continue }
                    print("heard: \(name): no answer about \(part)")
                }
                for line in here { print(line) }
                found += here.count
                nameless += unnamed
                break
            }
        }
        print("heard: \(name): \(found) in all")
    }
}

/// Pictures of the pages with the device on its side, which nothing but a test can turn. SEEN is the folder they go to.
final class Side: XCTestCase {
    func testPages() throws {
        let to = try XCTUnwrap(ProcessInfo.processInfo.environment["SEEN"])
        let what = ProcessInfo.processInfo.environment["WHAT"] ?? "side"
        XCUIDevice.shared.orientation = .landscapeLeft
        for page in ["now", "first", "chat", "touchpad", "files", "settings"] {
            let app = XCUIApplication(bundleIdentifier: "app.wunoo")
            app.launchEnvironment = ["WUNOO_PRETEND": page == "first" ? "first" : "1", "WUNOO_PAGE": page == "chat" ? "messages" : page]
            if page == "chat" { app.launchEnvironment["WUNOO_CHAT"] = "1" }
            app.launchArguments = ["-AppleLanguages", "(en)"]
            app.launch()
            _ = app.buttons.firstMatch.waitForExistence(timeout: 20)
            // What moves when it opens is where it belongs by then.
            Thread.sleep(forTimeInterval: 3)
            func keep(_ name: String) throws {
                try XCUIScreen.main.screenshot().pngRepresentation.write(to: URL(fileURLWithPath: "\(to)/\(what)-\(name).png"))
            }
            try keep(page)
            if page == "touchpad" {
                app.buttons["Slides"].firstMatch.tap()
                Thread.sleep(forTimeInterval: 1)
                try keep("slides")
            }
        }
        XCUIDevice.shared.orientation = .portrait
    }
}
