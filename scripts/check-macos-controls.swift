// Issue #3: use the real, packaged application's accessibility controls on a disposable hosted runner.
import AppKit
import ApplicationServices
import Foundation

enum Outcome: String { case passed, blocked, failed }
typealias Snapshot = [String: Any]
let env = ProcessInfo.processInfo.environment
let languageGroup: Set<String> = ["Interface Language","界面语言"]
let themeGroup: Set<String> = ["Workspace Theme","工作台主题"]
let nativePairs = [("Appearance","外观界面"),("General","常规设置"),("Keyboard shortcuts","快捷键"),("Theme","主题模式")]

func report(_ message: String) {
    print(message)
    if let path = env["GITHUB_STEP_SUMMARY"], let file = FileHandle(forWritingAtPath: path) {
        file.seekToEndOfFile()
        file.write(Data((message + "\n").utf8))
        file.closeFile()
    }
}

func until(_ seconds: TimeInterval, _ condition: () -> Bool) -> Bool {
    let deadline = Date().addingTimeInterval(seconds)
    repeat {
        if condition() { return true }
        Thread.sleep(forTimeInterval: 0.35)
    } while Date() < deadline
    return false
}

func attribute(_ element: AXUIElement, _ key: String) -> CFTypeRef? {
    var value: CFTypeRef?
    return AXUIElementCopyAttributeValue(element, key as CFString, &value) == .success ? value : nil
}

func childElements(_ element: AXUIElement, _ key: String) -> [AXUIElement] {
    return attribute(element, key) as? [AXUIElement] ?? []
}

func bounds(_ element: AXUIElement) -> CGRect? {
    guard let pos = attribute(element, "AXPosition"), CFGetTypeID(pos) == AXValueGetTypeID(),
          let size = attribute(element, "AXSize"), CFGetTypeID(size) == AXValueGetTypeID() else { return nil }
    var p = CGPoint.zero
    var s = CGSize.zero
    guard AXValueGetValue(pos as! AXValue, .cgPoint, &p),
          AXValueGetValue(size as! AXValue, .cgSize, &s), s.width > 0, s.height > 0 else { return nil }
    return CGRect(origin: p, size: s)
}

struct Harness {
    let pid: pid_t
    let app: AXUIElement
    let status: URL
    let since: Date

    func snapshot() -> Snapshot {
        guard let modified = try? status.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate,
              modified >= since, let bytes = try? Data(contentsOf: status),
              let data = (try? JSONSerialization.jsonObject(with: bytes)) as? Snapshot,
              (data["appPid"] as? NSNumber)?.int32Value == pid else { return [:] }
        return data
    }

    var appearance: Snapshot { snapshot()["appearance"] as? Snapshot ?? [:] }
    var panel: Snapshot { snapshot()["panel"] as? Snapshot ?? [:] }

    // Match allowlisted labels only. Never enter an editor, log AX text or capture a screen.
    func find(_ labels: Set<String>, roles: Set<String>, scroll: Bool = false, group: Set<String> = []) -> AXUIElement? {
        for win in childElements(app, "AXWindows") {
            guard let viewport = bounds(win) else { continue }
            var queue = [(win,group.isEmpty)]
            var next = 0
            while next < queue.count && next < 3000 {
                let (item, scoped) = queue[next]
                next += 1
                let role = attribute(item, "AXRole") as? String ?? ""
                if ["AXTextField", "AXTextArea", "AXSecureTextField"].contains(role) { continue }
                let isGroup = ["AXRadioGroup","AXGroup"].contains(role)
                let within = scoped || (isGroup && ["AXTitle","AXDescription"].contains {
                    key in group.contains(attribute(item,key) as? String ?? "")
                })
                if within && roles.contains(role) {
                    var keys = ["AXTitle", "AXDescription", "AXHelp"]
                    if role == "AXStaticText" { keys.append("AXValue") }
                    if keys.contains(where: { key in
                        guard let text = attribute(item, key) as? String else { return false }
                        return labels.contains(text.trimmingCharacters(in: .whitespacesAndNewlines))
                    }) {
                        if scroll { _ = AXUIElementPerformAction(item, "AXScrollToVisible" as CFString) }
                        if let frame = bounds(item), frame.intersects(viewport),
                           (attribute(item, "AXEnabled") as? Bool) != false { return item }
                    }
                }
                queue.append(contentsOf: childElements(item, "AXChildren").map { ($0,within) })
            }
        }
        return nil
    }

    func press(_ labels: Set<String>, roles: Set<String> = ["AXButton","AXLink","AXTab","AXRadioButton","AXPopUpButton"], group: Set<String> = []) -> Bool {
        guard let item = find(labels, roles: roles, scroll: true, group:group) else { return false }
        return AXUIElementPerformAction(item, kAXPressAction as CFString) == .success
    }

    func key(_ code: CGKeyCode, flags: CGEventFlags = []) {
        // Send just the native Settings shortcut or Escape to this verified process.
        for down in [true, false] {
            let event = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: down)
            event?.flags = flags
            event?.postToPid(pid)
        }
    }

    func selected(_ labels: Set<String>, group:Set<String>) -> Bool {
        guard let radio = find(labels, roles: ["AXRadioButton"], group:group) else { return false }
        return (attribute(radio,"AXValue") as? NSNumber)?.boolValue == true
    }

    func nativeLabels() -> Set<String> {
        let roles: Set<String> = ["AXStaticText","AXButton","AXLink","AXTab","AXRadioButton","AXHeading"]
        return Set(nativePairs.flatMap { [$0.0,$0.1] }.filter { find([$0],roles:roles) != nil })
    }

    func settings() -> Bool {
        func locate() -> Bool {
            return appearance["settingsInjected"] as? Bool == true &&
                find(["EN","中文"], roles:["AXRadioButton"], scroll:true, group:languageGroup) != nil
        }
        if locate() { return true }
        if !press(["Settings","系统设置","设置","Global Settings","全局设置"]) { key(43,flags:.maskCommand) }
        if until(4, locate) { return true }
        _ = press(["Appearance","外观界面"],roles:["AXButton","AXLink","AXRadioButton","AXTab","AXRow"])
        return until(8, locate)
    }

    func testLanguage() -> (Outcome,String) {
        let initial = appearance["lang"] as? String
        let order = initial == "en" ? ["zh","en"] : ["en","zh"]
        var evidence = [String:Set<String>]()
        for lang in order {
            let caption: Set<String> = [lang == "en" ? "EN" : "中文"]
            guard press(caption,roles:["AXRadioButton"], group:languageGroup) else { return (.blocked,"language radio inaccessible") }
            guard until(12, { appearance["lang"] as? String == lang && selected(caption,group:languageGroup) }) else {
                return (.failed,"language radio or runtime did not acknowledge the selection")
            }
            let expected: Set<String> = lang == "en" ? ["Appearance","General","Keyboard shortcuts","Theme"] : ["外观界面","常规设置","快捷键","主题模式"]
            guard until(5, { !nativeLabels().isDisjoint(with:expected) }) else {
                return (.blocked,"no matching visible host label to verify the translation")
            }
            evidence[lang] = nativeLabels()
        }
        let changed = nativePairs.contains { en, zh in
            evidence["en"]?.contains(en) == true && evidence["en"]?.contains(zh) == false &&
            evidence["zh"]?.contains(zh) == true && evidence["zh"]?.contains(en) == false
        }
        return changed ? (.passed,"both radios acknowledged; a visible native label switched languages") :
                         (.failed,"could not verify a native label switching between both languages")
    }

    func testThemes() -> (Outcome,String) {
        let captions: [(String,Set<String>)] = [("claude",["Claude","Claude 风格"]),("codex",["Codex","Codex 风格"]),("google",["Google","原生","Google 原生"])]
        for (mode, names) in captions {
            guard press(names,roles:["AXRadioButton"], group:themeGroup) else { return (.blocked,"theme radio inaccessible: " + mode) }
            guard until(12, {
                let state = appearance
                return state["mode"] as? String == mode && state["renderedTheme"] as? String == mode &&
                       state["styleMounted"] as? Bool == true && selected(names,group:themeGroup)
            }) else { return (.failed,"theme selection and computed theme did not agree: " + mode) }
        }
        return (.passed,"Claude, Codex and Google selected through visible radios and confirmed by rendered styles")
    }

    func testFooter() -> (Outcome,String) {
        let names: Set<String> = ["上下文统计","查看当前对话的上下文统计","Context Statistics","Context statistics"]
        func visible() -> Bool { return panel["mounted"] as? Bool == true && find(names,roles:["AXButton"]) != nil }
        if !visible() { key(53); if !until(3, visible) {
            _ = press(["New Conversation","New Chat","新建对话","新对话"])
        }}
        guard until(8, visible) else { return (.blocked,"no visible footer control in the clean workspace") }
        if panel["open"] as? Bool == true {
            guard press(names), until(5,{ panel["open"] as? Bool == false }) else { return (.failed,"could not close the existing statistics card") }
        }
        guard press(names) else { return (.blocked,"statistics button inaccessible") }
        guard until(10,{
            let state = panel
            return state["open"] as? Bool == true && (state["toolbarRings"] as? Int ?? 0) > 0 &&
                (state["cardWidth"] as? Int ?? 0) > 0 && (state["cardHeight"] as? Int ?? 0) > 0
        }) else { return (.failed,"press did not open a visible statistics card") }
        return (.passed,"visible footer button opened a nonempty statistics card with rings")
    }
}

func main() -> Int32 {
    let names = ["language","theme","footer"]
    func blocked(_ reason:String) -> Int32 {
        for name in names { report("2.42.0 \(name): blocked — \(reason)") }
        return 2
    }
    guard env["GITHUB_ACTIONS"] == "true", env["RUNNER_OS"] == "macOS",
          env["RUNNER_ENVIRONMENT"] == "github-hosted", let temp = env["RUNNER_TEMP"],
          CommandLine.arguments.count == 4 else { return blocked("isolated hosted macOS job required") }
    let args = CommandLine.arguments
    let status = URL(fileURLWithPath:args[1]).standardizedFileURL
    let marker = URL(fileURLWithPath:args[2]).standardizedFileURL
    let expected = URL(fileURLWithPath:args[3]).resolvingSymlinksInPath().standardizedFileURL
    let dir = URL(fileURLWithPath:temp).resolvingSymlinksInPath().standardizedFileURL.path + "/"
    let cache = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Library/Caches/antigravity-local-zh/status.json")
    guard status.path == cache.path, marker.resolvingSymlinksInPath().path.hasPrefix(dir),
          expected.path.hasPrefix(dir), let since = try? marker.resourceValues(forKeys:[.contentModificationDateKey]).contentModificationDate,
          let bytes = try? Data(contentsOf:status), let raw = (try? JSONSerialization.jsonObject(with:bytes)) as? Snapshot,
          let pid = (raw["appPid"] as? NSNumber)?.int32Value, pid > 0,
          let running = NSRunningApplication(processIdentifier:pid), running.bundleIdentifier == "com.google.antigravity",
          running.bundleURL?.resolvingSymlinksInPath().standardizedFileURL.path == expected.path,
          Bundle(url:expected)?.object(forInfoDictionaryKey:"CFBundleShortVersionString") as? String == "2.42.0" else {
        return blocked("fresh matching official 2.42.0 process unavailable")
    }
    let h = Harness(pid:pid,app:AXUIElementCreateApplication(pid),status:status,since:since)
    guard (h.snapshot()["pages"] as? Int ?? 0) > 0 else { return blocked("no fresh local renderer target") }
    // A fresh signed-out desktop may still be initializing. Record only numeric/enum evidence.
    // Observing an applied style or selected preference never proves a user clicked its control.
    let settleUntil = Date().addingTimeInterval(25)
    var observations = 0
    var maxLabels = 0
    repeat {
        let latest = h.snapshot()
        if let count = latest["labelsFound"] as? Int {
            observations += 1
            maxLabels = max(maxLabels, count)
        }
        Thread.sleep(forTimeInterval: 1)
    } while Date() < settleUntil
    let stable = h.snapshot()
    let appearance = stable["appearance"] as? Snapshot ?? [:]
    let footer = stable["panel"] as? Snapshot ?? [:]
    let mode = appearance["renderedTheme"] as? String ?? ""
    let rendered = ["claude","google","codex"].contains(mode) ? mode : "unknown"
    report("2.42.0 passive diagnostics (25s, samples=\(observations)): " +
           "pages=\(stable["pages"] as? Int ?? 0), labels=\(stable["labelsFound"] as? Int ?? 0), peakLabels=\(maxLabels), " +
           "styleMounted=\(appearance["styleMounted"] as? Bool == true), settingsInjected=\(appearance["settingsInjected"] as? Bool == true), " +
           "renderedTheme=\(rendered), panelMounted=\(footer["mounted"] as? Bool == true), toolbarRings=\(footer["toolbarRings"] as? Int ?? 0)")
    guard observations > 0, (stable["pages"] as? Int ?? 0) > 0 else { return blocked("packaged desktop renderer no longer observable") }
    guard AXIsProcessTrusted() else { return blocked("runner has no macOS Accessibility authorization") }
    AXUIElementSetMessagingTimeout(h.app, 1)
    let login = h.find(["Sign in with Google","Sign In with Google","使用 Google 登录","Sign in","登录"], roles:["AXButton","AXLink"]) != nil
    let settings = h.settings()
    let missing = login ? "sign-in shown; appearance controls unavailable" : "no accessible appearance controls"
    let results = [settings ? h.testLanguage() : (.blocked,missing), settings ? h.testThemes() : (.blocked,missing),h.testFooter()]
    for (name,res) in zip(names,results) { report("2.42.0 \(name): \(res.0.rawValue) — \(res.1)") }
    if results.contains(where:{ $0.0 == .failed }) { return 1 }
    return results.allSatisfy { $0.0 == .passed } ? 0 : 2
}
exit(main())
