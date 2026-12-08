import Quickshell
import Quickshell.Io
import Quickshell.Wayland
import QtQuick
import QtQuick.Controls as QQC
import QtQuick.Layouts
import qs.Commons
import qs.Ui

// Overlay that runs an AI action over the text the user selected in any
// window. The text is captured by bin/text-actions (the keybinding path) and
// handed in as `{"text": "..."}`; running, pasting and copying all go back
// through that script, which owns the provider config and the API key.
Item {
  id: root

  property string omarchyPath: Quickshell.env("OMARCHY_PATH")
  property var shell: null
  property var manifest: null

  property bool opened: false
  property string selectedText: ""
  property string filterText: ""
  property var allActions: []
  property var filtered: []
  property int selectedIndex: 0
  property string mode: "actions" // actions | result | settings | edit | profile
  property bool busy: false
  property var steps: []
  property var pendingStep: null
  property bool pendingReplace: false
  readonly property var lastStep: root.steps.length > 0 ? root.steps[root.steps.length - 1] : null
  readonly property string resultText: root.lastStep ? root.lastStep.output : ""
  // Actions with "options": N return N drafts split by --- lines; the user
  // picks one. chosenText is what copy, paste and follow-ups use.
  readonly property var options: root.lastStep && root.actionOptions(root.lastStep.action) > 1
    ? root.splitOptions(root.resultText) : []
  property int optionIndex: 0
  readonly property string chosenText: root.options.length > 1
    ? root.options[Math.min(root.optionIndex, root.options.length - 1)] : root.resultText
  property string errorText: ""
  property bool stagedSelection: false
  // Nothing was selected but the clipboard held an image (a screenshot): the
  // model reads the text from it.
  property bool stagedImage: false
  // The run started from an action whose result is copied, not pasted
  // (e.g. a reply: the selection is someone else's post).
  property bool copyMode: false

  // Settings: the model list lives in the one config file the script owns.
  property var config: ({ version: 2, defaultModel: "", models: [] })
  property var configModels: []
  property string defaultModelId: ""
  property string fallbackModelId: ""
  property int settingsIndex: 0
  property string editingId: ""
  property string settingsError: ""
  property string settingsNote: "" // result of Export / Import
  property string fLabel: ""
  property string fType: "openai"
  property string fBaseUrl: ""
  property string fModel: ""
  property string fApiKey: ""
  property string fApiKeyEnv: ""
  property string fKeyCommand: ""
  property string fEndpoint: ""
  property string fDeployment: ""
  property string fApiVersion: ""
  property string profileText: ""
  property string profileBack: "settings" // where Esc/Save on Profile returns
  // The Profile screen only matters when an action in actions.json uses it.
  readonly property bool usesProfile: root.allActions.some(function(a) { return a.profile === true })

  readonly property string pluginId: (root.manifest && root.manifest.id) || "nichovski.text-actions"
  readonly property string scriptPath: Quickshell.env("HOME") + "/.config/omarchy/plugins/" + root.pluginId + "/bin/text-actions"

  readonly property int maxText: 100000

  // Shares the [menu] surface tokens so themes style this like the menu.
  property color background: Color.menu.background
  property color foreground: Color.menu.text
  property color border: Color.menu.border
  property var borderSpec: Border.surfaceSpec("menu", "border", border, Math.max(1, Style.space(2)))
  property color scrim: Color.menu.scrim
  property color selectedBackground: Color.menu.selectedBackground
  property color selectedForeground: Color.menu.selectedText
  readonly property int cornerRadius: Style.cornerRadius
  property string fontFamily: Style.font.menuFamily
  property int contentMargin: Style.spacing.panelPadding
  property int contentSpacing: Style.spacing.sm
  property int cardWidth: Math.min(Style.space(640), panel.width - Style.gapsOut * 2)
  property int cardHeight: Math.min(Style.space(560), panel.height - Style.gapsOut * 2)
  property int rowHeight: Math.max(Style.space(42), Style.font.title + Style.spacing.controlPaddingY * 2)

  // --- lifecycle -------------------------------------------------------

  function open(payloadJson) {
    var payload = {}
    try { payload = JSON.parse(String(payloadJson || "{}")) } catch (e) { payload = {} }
    root.selectedText = String(payload.text || "")
    root.stagedSelection = payload.staged === true
    root.stagedImage = payload.image === true
    root.filterText = ""
    input.text = ""
    refineInput.text = ""
    root.selectedIndex = 0
    root.mode = "actions"
    root.busy = false
    root.steps = []
    root.errorText = ""
    root.refilter()
    root.opened = true
    if (root.stagedSelection) { selectionProc.running = false; selectionProc.running = true }
    Qt.callLater(function() { input.forceActiveFocus() })
  }

  function close() { root.opened = false }

  function dismiss() {
    root.opened = false
    if (root.shell && typeof root.shell.hide === "function")
      root.shell.hide(root.pluginId)
  }

  // Read by `text-actions toggle` so the keybinding knows whether to close.
  function isOpen() { return root.opened ? "true" : "false" }

  // --- actions ---------------------------------------------------------

  function setActions(list) {
    root.allActions = Array.isArray(list) ? list : []
    root.refilter()
  }

  function refilter() {
    var q = root.filterText.trim().toLowerCase()
    if (!q) {
      root.filtered = root.allActions.slice()
    } else {
      root.filtered = root.allActions.filter(function(a) {
        return String(a.label).toLowerCase().indexOf(q) !== -1
      })
    }
    if (root.selectedIndex >= root.filtered.length)
      root.selectedIndex = Math.max(0, root.filtered.length - 1)
  }

  function move(delta) {
    if (root.filtered.length === 0) return
    root.selectedIndex = (root.selectedIndex + delta + root.filtered.length) % root.filtered.length
  }

  function submit() {
    if (root.busy) return
    if (root.filtered.length > 0) {
      root.runAction(root.filtered[Math.max(0, Math.min(root.selectedIndex, root.filtered.length - 1))].id)
    } else if (root.filterText.trim() !== "") {
      root.runCustom(root.filterText.trim())
    }
  }

  // A run is one step: { input, output, action, instruction, fromSelection }.
  // The first step works on the selection; follow-ups work on the current result. Undo pops a
  // step, regenerate re-runs the last one on the same input.
  function actionLabel(id) {
    for (var i = 0; i < root.allActions.length; i++)
      if (root.allActions[i].id === id) return String(root.allActions[i].label)
    return id
  }

  function startStep(step, replaceLast) {
    if (root.busy) return
    root.mode = "result"
    root.busy = true
    root.errorText = ""
    root.pendingStep = step
    root.pendingReplace = replaceLast
    var args = [root.scriptPath, "run"]
    if (step.action !== "") {
      args.push("--action"); args.push(step.action)
      if (step.instruction !== "") { args.push("--instruction"); args.push(step.instruction) }
    }
    else args.push("--custom")
    var payload = step.action === "" ? step.instruction + "\n" : ""
    if (step.fromSelection && root.stagedSelection) {
      args.push("--staged")
    } else {
      // Follow-ups send their input over stdin, never on the command line.
      args.push("--stdin")
      payload += step.input
    }
    runProc.payload = payload
    runProc.stdinEnabled = true
    runProc.command = args
    runProc.running = true
    Qt.callLater(function() { refineInput.forceActiveFocus() })
  }

  function finishStep(output) {
    var step = root.pendingStep
    step.output = output
    var list = root.steps.slice()
    if (root.pendingReplace && list.length > 0) list[list.length - 1] = step
    else list.push(step)
    root.steps = list
    root.optionIndex = 0
  }

  function actionOptions(id) {
    for (var i = 0; i < root.allActions.length; i++)
      if (root.allActions[i].id === id) return Number(root.allActions[i].options || 1)
    return 1
  }

  function splitOptions(text) {
    var parts = String(text).split(/\n\s*-{3,}\s*\n/).map(function(p) {
      return p.trim().replace(/^(\d+[.)]|[-*])\s+/, "")
    }).filter(function(p) { return p !== "" })
    return parts.length > 1 ? parts : []
  }

  function moveOption(delta) {
    if (root.options.length < 2) return
    root.optionIndex = (root.optionIndex + delta + root.options.length) % root.options.length
  }

  function copyOption(n) {
    if (n >= root.options.length) return
    root.optionIndex = n
    root.copyResult()
  }

  function actionOutput(id) {
    for (var i = 0; i < root.allActions.length; i++)
      if (root.allActions[i].id === id) return String(root.allActions[i].output || "replace")
    return "replace"
  }

  // Optional quick variants of an action, e.g. reply tones:
  // [{ label, instruction }]. The variant re-runs the action on the original
  // input with the instruction as extra direction.
  function actionVariants(id) {
    for (var i = 0; i < root.allActions.length; i++)
      if (root.allActions[i].id === id) return root.allActions[i].variants || []
    return []
  }

  function runVariant(v) {
    if (root.busy || root.steps.length === 0) return
    var first = root.steps[0]
    root.startStep({ input: first.input, output: "", action: first.action, instruction: String(v.instruction), fromSelection: first.fromSelection }, false)
  }

  function runAction(id) {
    root.steps = []
    root.copyMode = root.actionOutput(id) === "copy"
    root.startStep({ input: root.selectedText, output: "", action: id, instruction: "", fromSelection: true }, false)
  }

  function runCustom(instruction) {
    root.steps = []
    root.copyMode = false
    root.startStep({ input: root.selectedText, output: "", action: "", instruction: instruction, fromSelection: true }, false)
  }

  function followUp(id) {
    if (root.chosenText === "") return
    root.startStep({ input: root.chosenText, output: "", action: id, instruction: "", fromSelection: false }, false)
  }

  function refine(instruction) {
    if (root.chosenText === "" || instruction.trim() === "") return
    refineInput.text = ""
    root.startStep({ input: root.chosenText, output: "", action: "", instruction: instruction.trim(), fromSelection: false }, false)
  }

  function regenerate() {
    if (root.busy || root.steps.length === 0) return
    var last = root.steps[root.steps.length - 1]
    root.startStep({ input: last.input, output: "", action: last.action, instruction: last.instruction, fromSelection: last.fromSelection }, true)
  }

  function undoStep() {
    if (root.busy || root.steps.length < 2) return
    root.steps = root.steps.slice(0, -1)
    root.errorText = ""
    stageProc.payload = root.resultText
    stageProc.stdinEnabled = true
    stageProc.running = true
  }

  function backToActions() {
    if (root.busy) return
    root.steps = []
    root.showActions()
  }

  function showActions() {
    root.mode = "actions"
    Qt.callLater(function() { input.forceActiveFocus() })
  }

  // paste/copy read the staged result; with options, stage the chosen one first.
  function withChosen(then) {
    if (root.options.length < 2) { then(); return }
    stageProc.payload = root.chosenText
    stageProc.after = then
    stageProc.stdinEnabled = true
    stageProc.running = true
  }

  function replaceSelection() {
    if (root.busy || root.chosenText === "") return
    root.dismiss()
    root.withChosen(function() {
      pasteProc.command = [root.scriptPath, "paste"]
      pasteProc.running = true
    })
  }

  // Enter on the result: copy for copy-mode runs, otherwise replace.
  function acceptResult() {
    if (root.copyMode) root.copyResult()
    else root.replaceSelection()
  }

  function copyResult() {
    if (root.busy || root.chosenText === "") return
    root.withChosen(function() {
      copyProc.command = [root.scriptPath, "copy"]
      copyProc.running = true
    })
    root.dismiss()
  }

  // --- diff ------------------------------------------------------------

  // Words and single punctuation marks, each with its trailing whitespace, so
  // "must" -> "must." marks only the ".". QML's JS engine has no \p{L}, so
  // letters are ASCII words plus Latin accents, Greek and Cyrillic.
  function tokenize(s) {
    return String(s).match(/\s+|[\wÀ-ɏͰ-ϿЀ-ԯ]+\s*|[^\s\wÀ-ɏͰ-ϿЀ-ԯ]\s*/g) || []
  }

  function escapeHtml(s) {
    return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;").replace(/\n/g, "<br>")
  }

  // Rich text of the result with added words highlighted and removed words
  // struck through. Returns "" when there is nothing useful to show (no
  // original text, no change, or too long for the O(n*m) table).
  function diffHtml(before, after) {
    if (before === "" || after === "" || before === after) return ""
    var a = root.tokenize(before), b = root.tokenize(after)
    var n = a.length, m = b.length
    if (n * m > 4000000) return ""

    // Tokens compare without their trailing whitespace, so a changed space
    // or line break does not mark the word before it.
    var ka = a.map(function(t) { return t.trim() }), kb = b.map(function(t) { return t.trim() })

    // lcs[i][j] = length of the longest common run of a[i..] and b[j..].
    var lcs = new Array(n + 1)
    for (var i = 0; i <= n; i++) lcs[i] = new Int32Array(m + 1)
    for (i = n - 1; i >= 0; i--)
      for (var j = m - 1; j >= 0; j--)
        lcs[i][j] = ka[i] === kb[j] ? lcs[i + 1][j + 1] + 1 : Math.max(lcs[i + 1][j], lcs[i][j + 1])

    // Only the visible part of a token is marked; its whitespace stays plain.
    function mark(t, open, close) {
      var word = t.replace(/\s+$/, "")
      return (word !== "" ? open + root.escapeHtml(word) + close : "") + root.escapeHtml(t.slice(word.length))
    }

    var add = '<span style="background-color:' + Qt.rgba(Color.accent.r, Color.accent.g, Color.accent.b, 0.3).toString() + '">'
    var del = '<s style="color:' + Color.urgent.toString() + '">'
    var out = ""
    i = 0; j = 0
    while (i < n || j < m) {
      if (i < n && j < m && ka[i] === kb[j]) {
        out += root.escapeHtml(b[j]); i++; j++
      } else if (i < n && (j >= m || lcs[i + 1][j] >= lcs[i][j + 1])) {
        if (ka[i] !== "") out += mark(a[i].replace(/\s+$/, " "), del, "</s>")
        i++
      } else {
        out += mark(b[j], add, "</span>"); j++
      }
    }
    return '<span style="white-space:pre-wrap">' + out + '</span>'
  }

  // --- settings --------------------------------------------------------

  function reloadConfig() {
    configProc.running = false
    configProc.running = true
  }

  function applyConfig(jsonText) {
    var cfg = {}
    try { cfg = JSON.parse(String(jsonText || "{}")) } catch (e) { cfg = {} }
    root.config = cfg
    root.configModels = Array.isArray(cfg.models) ? cfg.models : []
    root.defaultModelId = String(cfg.defaultModel || "")
    root.fallbackModelId = String(cfg.fallbackModel || "")
    root.profileText = String(cfg.profile || "")
    if (root.settingsIndex >= root.configModels.length)
      root.settingsIndex = Math.max(0, root.configModels.length - 1)
    if (root.mode === "settings")
      Qt.callLater(function() { settingsView.forceActiveFocus() })
  }

  function openSettings() {
    root.settingsError = ""
    root.settingsNote = ""
    root.mode = "settings"
    root.reloadConfig()
  }

  function selectForEdit(m) {
    root.editingId = String(m.id || "")
    root.fLabel = String(m.label || "")
    root.fType = String(m.type || "openai")
    root.fBaseUrl = String(m.baseUrl || "")
    root.fModel = String(m.model || "")
    root.fApiKey = String(m.apiKey || "")
    root.fApiKeyEnv = String(m.apiKeyEnv || "")
    root.fKeyCommand = String(m.keyCommand || "")
    root.fEndpoint = String(m.endpoint || "")
    root.fDeployment = String(m.deployment || "")
    root.fApiVersion = String(m.apiVersion || "2024-10-21")
    root.settingsError = ""
    root.mode = "edit"
  }

  function newModel() {
    root.selectForEdit({ id: "", label: "", type: "openai" })
  }

  function saveModel() {
    root.settingsError = ""
    if (root.fModel.trim() === "") { root.settingsError = "The model field is required."; return }
    var m = {
      id: root.editingId,
      label: root.fLabel.trim() !== "" ? root.fLabel.trim() : root.fModel.trim(),
      type: root.fType,
      model: root.fModel.trim(),
      baseUrl: root.fBaseUrl.trim(),
      apiKey: root.fApiKey,
      apiKeyEnv: root.fApiKeyEnv.trim(),
      keyCommand: root.fKeyCommand.trim(),
      endpoint: root.fEndpoint.trim(),
      deployment: root.fDeployment.trim(),
      apiVersion: root.fApiVersion.trim()
    }
    saveProc.payload = JSON.stringify(m)
    saveProc.running = true
  }

  function deleteModel() {
    if (root.editingId === "") return
    deleteProc.command = [root.scriptPath, "model-delete", root.editingId]
    deleteProc.running = true
  }

  function openProfile(back) {
    root.profileBack = back || "settings"
    root.settingsError = ""
    profileArea.text = root.profileText
    root.mode = "profile"
    Qt.callLater(function() { profileArea.forceActiveFocus() })
  }

  function saveProfile() {
    root.settingsError = ""
    profileSaveProc.payload = profileArea.text
    profileSaveProc.stdinEnabled = true
    profileSaveProc.running = true
  }

  function leaveProfile() {
    root.settingsError = ""
    if (root.profileBack === "actions") root.showActions()
    else { root.mode = "settings"; Qt.callLater(function() { settingsView.forceActiveFocus() }) }
  }

  function useModel(id) {
    useProc.command = [root.scriptPath, "set-model", id]
    useProc.running = true
  }

  // The fallback answers when the chosen model's content filter blocks a request.
  function useFallback(id) {
    useProc.command = [root.scriptPath, "set-fallback", id]
    useProc.running = true
  }

  // --- processes -------------------------------------------------------

  Process {
    id: listProc
    command: [root.scriptPath, "list"]
    stdout: StdioCollector {
      waitForEnd: true
      onStreamFinished: {
        try { root.setActions(JSON.parse(text)) } catch (e) { root.setActions([]) }
      }
    }
  }

  Process {
    id: runProc
    property string payload: ""
    property string output: ""
    stdinEnabled: true
    onStarted: {
      if (runProc.payload !== "") write(runProc.payload)
      runProc.payload = ""
      runProc.stdinEnabled = false
    }
    stdout: StdioCollector {
      waitForEnd: true
      onStreamFinished: runProc.output = text.slice(0, root.maxText)
    }
    stderr: StdioCollector {
      waitForEnd: true
      onStreamFinished: root.errorText = text.trim().slice(0, root.maxText)
    }
    onExited: function(exitCode) {
      root.busy = false
      if (exitCode === 0 && runProc.output !== "") root.finishStep(runProc.output)
      else if (root.errorText === "") root.errorText = "Request failed"
      runProc.output = ""
    }
  }

  // After an undo, makes the shown result the one paste/copy use.
  Process {
    id: stageProc
    property string payload: ""
    stdinEnabled: true
    property var after: null
    command: [root.scriptPath, "stage-result"]
    onStarted: {
      write(stageProc.payload)
      stageProc.payload = ""
      stageProc.stdinEnabled = false
    }
    onExited: function(code) {
      var then = stageProc.after
      stageProc.after = null
      if (code === 0 && then) then()
    }
  }

  Process {
    id: selectionProc
    command: [root.scriptPath, "selection"]
    stdout: StdioCollector { waitForEnd: true; onStreamFinished: root.selectedText = text.slice(0, root.maxText) }
  }

  Process { id: pasteProc }
  Process { id: copyProc }

  Process {
    id: configProc
    command: [root.scriptPath, "config"]
    stdout: StdioCollector { waitForEnd: true; onStreamFinished: root.applyConfig(text.slice(0, 1000000)) }
    stderr: StdioCollector { waitForEnd: true; onStreamFinished: if (text.trim() !== "") root.settingsError = text.trim().slice(0, root.maxText) }
  }

  Process {
    id: saveProc
    property string payload: ""
    stdinEnabled: true
    command: [root.scriptPath, "model-save"]
    onStarted: {
      if (saveProc.payload !== "") {
        write(saveProc.payload + "\n")
        saveProc.payload = ""
      }
    }
    stdout: StdioCollector { waitForEnd: true }
    stderr: StdioCollector { waitForEnd: true; onStreamFinished: if (text.trim() !== "") root.settingsError = text.trim().slice(0, root.maxText) }
    onExited: function(code) {
      if (code === 0) { root.mode = "settings"; root.reloadConfig() }
      else if (root.settingsError === "") root.settingsError = "Could not save the model."
    }
  }

  Process {
    id: deleteProc
    stderr: StdioCollector { waitForEnd: true; onStreamFinished: if (text.trim() !== "") root.settingsError = text.trim().slice(0, root.maxText) }
    onExited: function(code) {
      if (code === 0) { root.mode = "settings"; root.reloadConfig() }
      else if (root.settingsError === "") root.settingsError = "Could not delete the model."
    }
  }

  Process {
    id: profileSaveProc
    property string payload: ""
    stdinEnabled: true
    command: [root.scriptPath, "profile-save"]
    onStarted: {
      write(profileSaveProc.payload)
      profileSaveProc.payload = ""
      profileSaveProc.stdinEnabled = false
    }
    stderr: StdioCollector { waitForEnd: true; onStreamFinished: if (text.trim() !== "") root.settingsError = text.trim().slice(0, root.maxText) }
    onExited: function(code) {
      if (code === 0) { root.reloadConfig(); root.leaveProfile() }
      else if (root.settingsError === "") root.settingsError = "Could not save the profile."
    }
  }

  // Export / Import of the settings file (~/text-actions-settings.json), to
  // reuse the same models and profile on another computer.
  function transferSettings(cmd) {
    if (transferProc.running) return
    root.settingsError = ""
    root.settingsNote = ""
    transferProc.command = [root.scriptPath, cmd]
    transferProc.running = true
  }

  Process {
    id: transferProc
    stdout: StdioCollector { waitForEnd: true; onStreamFinished: root.settingsNote = text.trim().slice(0, 1000) }
    stderr: StdioCollector { waitForEnd: true; onStreamFinished: if (text.trim() !== "") root.settingsError = text.trim().slice(0, root.maxText) }
    onExited: function(code) { if (code === 0) root.reloadConfig() }
  }

  Process {
    id: useProc
    stderr: StdioCollector { waitForEnd: true; onStreamFinished: if (text.trim() !== "") root.settingsError = text.trim().slice(0, root.maxText) }
    onExited: function(code) {
      if (code === 0) root.reloadConfig()
      else if (root.settingsError === "") root.settingsError = "Could not set the default model."
    }
  }

  Component.onCompleted: {
    listProc.running = true
    configProc.running = true
  }

  // --- UI --------------------------------------------------------------

  PanelWindow {
    id: panel
    visible: root.opened
    anchors { top: true; bottom: true; left: true; right: true }
    color: "transparent"
    WlrLayershell.namespace: "omarchy-text-actions"
    WlrLayershell.layer: WlrLayer.Overlay
    WlrLayershell.keyboardFocus: WlrKeyboardFocus.Exclusive
    exclusionMode: ExclusionMode.Ignore

    Rectangle {
      anchors.fill: parent
      color: root.scrim
    }

    MouseArea {
      anchors.fill: parent
      onClicked: root.dismiss()
    }

    BorderSurface {
      id: card
      width: root.cardWidth
      height: root.cardHeight
      radius: root.cornerRadius
      anchors.centerIn: parent
      color: root.background
      borderSpec: root.borderSpec
      padding: root.contentMargin

      MouseArea { anchors.fill: parent; onClicked: {} }

      // --- Settings: manage models ------------------------------------
      ColumnLayout {
        id: settingsView
        anchors.fill: parent
        anchors.topMargin: card.contentTopInset
        anchors.rightMargin: card.contentRightInset
        anchors.bottomMargin: card.contentBottomInset
        anchors.leftMargin: card.contentLeftInset
        visible: root.mode === "settings"
        focus: root.mode === "settings"
        spacing: root.contentSpacing
        Keys.onPressed: function(event) {
          if (event.key === Qt.Key_Escape) {
            root.showActions()
            event.accepted = true
          } else if (event.key === Qt.Key_Down) {
            if (root.configModels.length > 0) root.settingsIndex = Math.min(root.settingsIndex + 1, root.configModels.length - 1)
            event.accepted = true
          } else if (event.key === Qt.Key_Up) {
            if (root.configModels.length > 0) root.settingsIndex = Math.max(root.settingsIndex - 1, 0)
            event.accepted = true
          } else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
            if (root.settingsIndex < root.configModels.length) root.selectForEdit(root.configModels[root.settingsIndex])
            event.accepted = true
          } else if (event.text === "n") {
            root.newModel()
            event.accepted = true
          } else if (event.text === "p" && root.usesProfile) {
            root.openProfile("settings")
            event.accepted = true
          }
        }

        RowLayout {
          Layout.fillWidth: true
          spacing: root.contentSpacing
          Text {
            Layout.fillWidth: true
            textFormat: Text.PlainText
            text: "Models"
            color: root.foreground
            font.family: root.fontFamily
            font.pixelSize: Style.font.title
          }
          Button {
            visible: root.usesProfile
            text: "Profile"
            tooltipText: "p"
            foreground: root.foreground
            onClicked: root.openProfile("settings")
          }
          Button {
            text: "Export"
            tooltipText: "Save models and profile to ~/text-actions-settings.json (API keys left out)"
            foreground: root.foreground
            onClicked: root.transferSettings("export")
          }
          Button {
            text: "Import"
            tooltipText: "Replace settings with ~/text-actions-settings.json (old ones kept as config.json.bak)"
            foreground: root.foreground
            onClicked: root.transferSettings("import")
          }
          Button {
            text: "+ Add"
            foreground: root.foreground
            accent: Color.accent
            onClicked: root.newModel()
          }
        }

        Text {
          Layout.fillWidth: true
          visible: root.settingsError !== ""
          textFormat: Text.PlainText
          text: root.settingsError
          color: Color.urgent
          font.family: root.fontFamily
          font.pixelSize: Style.font.caption
          wrapMode: Text.WordWrap
        }

        Text {
          Layout.fillWidth: true
          visible: root.settingsNote !== ""
          textFormat: Text.PlainText
          text: root.settingsNote
          color: root.foreground
          opacity: 0.7
          font.family: root.fontFamily
          font.pixelSize: Style.font.caption
          wrapMode: Text.WordWrap
        }

        Text {
          Layout.fillWidth: true
          visible: root.configModels.length === 0
          textFormat: Text.PlainText
          text: "No models yet. Press “+ Add” to configure one."
          color: root.foreground
          opacity: 0.7
          font.family: root.fontFamily
          font.pixelSize: Style.font.body
          wrapMode: Text.WordWrap
        }

        ListView {
          id: modelList
          Layout.fillWidth: true
          Layout.fillHeight: true
          visible: root.configModels.length > 0
          clip: true
          model: root.configModels
          boundsBehavior: Flickable.StopAtBounds
          spacing: Style.space(2)

          delegate: Rectangle {
            required property var modelData
            required property int index
            readonly property bool hot: index === root.settingsIndex
            readonly property bool isDefault: root.defaultModelId === modelData.id

            width: modelList.width
            height: root.rowHeight
            radius: root.cornerRadius
            color: hot ? root.selectedBackground : "transparent"

            RowLayout {
              anchors.fill: parent
              anchors.leftMargin: Style.spacing.controlPaddingX
              anchors.rightMargin: Style.spacing.controlPaddingX
              spacing: Style.spacing.controlPaddingX

              Text {
                textFormat: Text.PlainText
                text: isDefault ? "●" : "○"
                color: hot ? root.selectedForeground : root.foreground
                font.pixelSize: Style.font.body
                Layout.preferredWidth: Style.space(18)
              }

              ColumnLayout {
                Layout.fillWidth: true
                spacing: 0
                Text {
                  textFormat: Text.PlainText
                  text: modelData.label || modelData.id
                  color: hot ? root.selectedForeground : root.foreground
                  font.family: root.fontFamily
                  font.pixelSize: Style.font.body
                  elide: Text.ElideRight
                  Layout.fillWidth: true
                }
                Text {
                  textFormat: Text.PlainText
                  text: (modelData.type === "azure" ? "Azure · " : "") + (modelData.model || "")
                    + (root.fallbackModelId === modelData.id ? "  · fallback" : "")
                  color: hot ? root.selectedForeground : root.foreground
                  opacity: 0.6
                  font.family: root.fontFamily
                  font.pixelSize: Style.font.caption
                  elide: Text.ElideRight
                  Layout.fillWidth: true
                }
              }

              Button {
                visible: !isDefault
                text: "Use"
                foreground: hot ? root.selectedForeground : root.foreground
                onClicked: root.useModel(modelData.id)
              }
            }

            MouseArea {
              anchors.fill: parent
              anchors.rightMargin: Style.space(72)
              hoverEnabled: true
              cursorShape: Qt.PointingHandCursor
              onContainsMouseChanged: if (containsMouse) root.settingsIndex = index
              onClicked: root.selectForEdit(modelData)
            }
          }
        }

        Text {
          Layout.fillWidth: true
          textFormat: Text.PlainText
          text: root.usesProfile ? "Enter edit  ·  n new  ·  p profile  ·  Esc close" : "Enter edit  ·  n new  ·  Esc close"
          color: root.foreground
          opacity: 0.55
          font.family: root.fontFamily
          font.pixelSize: Style.font.caption
        }
      }

      // --- Edit one model ---------------------------------------------
      Flickable {
        id: editView
        anchors.fill: parent
        anchors.topMargin: card.contentTopInset
        anchors.rightMargin: card.contentRightInset
        anchors.bottomMargin: card.contentBottomInset
        anchors.leftMargin: card.contentLeftInset
        visible: root.mode === "edit"
        focus: root.mode === "edit"
        clip: true
        contentWidth: width
        contentHeight: editCol.implicitHeight
        boundsBehavior: Flickable.StopAtBounds
        Keys.onPressed: function(event) {
          if (event.key === Qt.Key_Escape) {
            root.settingsError = ""
            root.mode = "settings"
            event.accepted = true
          } else if (event.key === Qt.Key_S && (event.modifiers & Qt.ControlModifier)) {
            root.saveModel()
            event.accepted = true
          }
        }

        ColumnLayout {
          id: editCol
          width: editView.width
          spacing: root.contentSpacing

          Text {
            Layout.fillWidth: true
            textFormat: Text.PlainText
            text: root.editingId === "" ? "New model" : "Edit model"
            color: root.foreground
            font.family: root.fontFamily
            font.pixelSize: Style.font.title
          }

          Text {
            Layout.fillWidth: true
            visible: root.settingsError !== ""
            textFormat: Text.PlainText
            text: root.settingsError
            color: Color.urgent
            font.family: root.fontFamily
            font.pixelSize: Style.font.caption
            wrapMode: Text.WordWrap
          }

          TextField {
            Layout.fillWidth: true
            placeholderText: "Name (e.g. Claude Sonnet)"
            text: root.fLabel
            foreground: root.foreground
            onTextEdited: root.fLabel = text
          }

          Dropdown {
            Layout.fillWidth: true
            label: "API type"
            value: root.fType
            options: [
              { value: "openai", label: "OpenAI-compatible" },
              { value: "azure", label: "Azure OpenAI" }
            ]
            foreground: root.foreground
            onChanged: root.fType = value
          }

          TextField {
            Layout.fillWidth: true
            visible: root.fType !== "azure"
            placeholderText: "Base URL (e.g. https://openrouter.ai/api/v1)"
            text: root.fBaseUrl
            foreground: root.foreground
            onTextEdited: root.fBaseUrl = text
          }

          TextField {
            Layout.fillWidth: true
            placeholderText: "Model (e.g. openai/gpt-4o-mini)"
            text: root.fModel
            foreground: root.foreground
            onTextEdited: root.fModel = text
          }

          TextField {
            Layout.fillWidth: true
            visible: root.fType === "azure"
            placeholderText: "Endpoint (https://<resource>.openai.azure.com)"
            text: root.fEndpoint
            foreground: root.foreground
            onTextEdited: root.fEndpoint = text
          }

          TextField {
            Layout.fillWidth: true
            visible: root.fType === "azure"
            placeholderText: "Deployment name"
            text: root.fDeployment
            foreground: root.foreground
            onTextEdited: root.fDeployment = text
          }

          TextField {
            Layout.fillWidth: true
            visible: root.fType === "azure"
            placeholderText: "API version"
            text: root.fApiVersion
            foreground: root.foreground
            onTextEdited: root.fApiVersion = text
          }

          TextField {
            Layout.fillWidth: true
            placeholderText: "API key (stored in the config file)"
            password: true
            text: root.fApiKey
            foreground: root.foreground
            onTextEdited: root.fApiKey = text
          }

          TextField {
            Layout.fillWidth: true
            placeholderText: "API key env var (optional)"
            text: root.fApiKeyEnv
            foreground: root.foreground
            onTextEdited: root.fApiKeyEnv = text
          }

          TextField {
            Layout.fillWidth: true
            placeholderText: "Key command (optional, e.g. pass show openai)"
            text: root.fKeyCommand
            foreground: root.foreground
            onTextEdited: root.fKeyCommand = text
          }

          Text {
            Layout.fillWidth: true
            textFormat: Text.PlainText
            text: "Key order: API key, then env var, then command."
            color: root.foreground
            opacity: 0.55
            font.family: root.fontFamily
            font.pixelSize: Style.font.caption
          }

          RowLayout {
            Layout.fillWidth: true
            spacing: root.contentSpacing
            Button {
              text: "Save"
              selected: true
              foreground: root.foreground
              accent: Color.accent
              onClicked: root.saveModel()
            }
            Button {
              visible: root.editingId !== "" && root.defaultModelId !== root.editingId
              text: "Set as default"
              foreground: root.foreground
              onClicked: root.useModel(root.editingId)
            }
            Button {
              visible: root.editingId !== ""
              text: root.fallbackModelId === root.editingId ? "Clear fallback" : "Set as fallback"
              tooltipText: "Answers when another model's content filter blocks a request"
              foreground: root.foreground
              onClicked: root.useFallback(root.fallbackModelId === root.editingId ? "" : root.editingId)
            }
            Item { Layout.fillWidth: true }
            Button {
              visible: root.editingId !== ""
              text: "Delete"
              foreground: Color.urgent
              onClicked: root.deleteModel()
            }
            Button {
              text: "Back"
              foreground: root.foreground
              onClicked: { root.settingsError = ""; root.mode = "settings" }
            }
          }

          Text {
            Layout.fillWidth: true
            textFormat: Text.PlainText
            text: "Ctrl+S save  ·  Esc back"
            color: root.foreground
            opacity: 0.55
            font.family: root.fontFamily
            font.pixelSize: Style.font.caption
          }
        }
      }

      // --- Profile: who you are, sent with "profile" actions -----------
      ColumnLayout {
        id: profileView
        anchors.fill: parent
        anchors.topMargin: card.contentTopInset
        anchors.rightMargin: card.contentRightInset
        anchors.bottomMargin: card.contentBottomInset
        anchors.leftMargin: card.contentLeftInset
        visible: root.mode === "profile"
        spacing: root.contentSpacing

        Text {
          Layout.fillWidth: true
          textFormat: Text.PlainText
          text: "Profile"
          color: root.foreground
          font.family: root.fontFamily
          font.pixelSize: Style.font.title
        }

        Text {
          Layout.fillWidth: true
          textFormat: Text.PlainText
          text: "Who you are, what you build, how you write. Sample posts help. Sent as context with actions that use the profile."
          color: root.foreground
          opacity: 0.7
          font.family: root.fontFamily
          font.pixelSize: Style.font.caption
          wrapMode: Text.WordWrap
        }

        Text {
          Layout.fillWidth: true
          visible: root.settingsError !== ""
          textFormat: Text.PlainText
          text: root.settingsError
          color: Color.urgent
          font.family: root.fontFamily
          font.pixelSize: Style.font.caption
          wrapMode: Text.WordWrap
        }

        // The kit has no multi-line input, so this is Qt's TextArea dressed
        // like the kit's TextField.
        QQC.ScrollView {
          Layout.fillWidth: true
          Layout.fillHeight: true
          background: BorderSurface {
            color: Style.controlFill(profileArea.activeFocus, false, root.foreground, Color.accent)
            borderSpec: Border.controlSpec(profileArea.activeFocus ? "focus" : "normal", root.foreground, Color.accent)
            radius: Style.cornerRadius
          }

          QQC.TextArea {
            id: profileArea
            wrapMode: TextEdit.Wrap
            placeholderText: "e.g. Indie dev building Omarchy plugins. Direct, practical, a bit dry. No hype."
            placeholderTextColor: Qt.darker(root.foreground, 1.6)
            color: root.foreground
            selectionColor: Style.selectionFillFor(root.foreground, Color.accent)
            selectedTextColor: root.foreground
            font.family: root.fontFamily
            font.pixelSize: Style.font.body
            padding: Style.spacing.controlPaddingX
            background: null
            Keys.priority: Keys.BeforeItem
            Keys.onPressed: function(event) {
              if (event.key === Qt.Key_Escape) {
                root.leaveProfile()
                event.accepted = true
              } else if (event.key === Qt.Key_S && (event.modifiers & Qt.ControlModifier)) {
                root.saveProfile()
                event.accepted = true
              }
            }
          }
        }

        RowLayout {
          Layout.fillWidth: true
          spacing: root.contentSpacing
          Button {
            text: "Save"
            selected: true
            foreground: root.foreground
            accent: Color.accent
            onClicked: root.saveProfile()
          }
          Item { Layout.fillWidth: true }
          Button {
            text: "Back"
            foreground: root.foreground
            onClicked: root.leaveProfile()
          }
        }

        Text {
          Layout.fillWidth: true
          textFormat: Text.PlainText
          text: "Ctrl+S save  ·  Esc back"
          color: root.foreground
          opacity: 0.55
          font.family: root.fontFamily
          font.pixelSize: Style.font.caption
        }
      }

      ColumnLayout {
        anchors.fill: parent
        anchors.topMargin: card.contentTopInset
        anchors.rightMargin: card.contentRightInset
        anchors.bottomMargin: card.contentBottomInset
        anchors.leftMargin: card.contentLeftInset
        visible: root.mode === "actions" || root.mode === "result"
        spacing: root.contentSpacing

        TextField {
          id: input
          Layout.fillWidth: true
          visible: root.mode === "actions"
          placeholderText: "What to do with the selected text?"
          font.family: root.fontFamily
          foreground: root.foreground
          onTextChanged: {
            root.filterText = text
            root.selectedIndex = 0
            root.refilter()
          }
          Keys.priority: Keys.BeforeItem
          Keys.onPressed: function(event) {
            if (event.key === Qt.Key_Escape) {
              root.dismiss()
              event.accepted = true
            } else if (event.key === Qt.Key_Comma && (event.modifiers & Qt.ControlModifier)) {
              root.openSettings()
              event.accepted = true
            } else if ((event.modifiers & Qt.ControlModifier) && event.key >= Qt.Key_1 && event.key <= Qt.Key_9) {
              // Ctrl+N runs the Nth item of the (filtered) list.
              var n = event.key - Qt.Key_1
              if (!root.busy && n < root.filtered.length) root.runAction(root.filtered[n].id)
              event.accepted = true
            } else if (event.key === Qt.Key_Down) {
              root.move(1)
              event.accepted = true
            } else if (event.key === Qt.Key_Up) {
              root.move(-1)
              event.accepted = true
            } else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
              root.submit()
              event.accepted = true
            }
          }
        }

        // Preview of what will be edited.
        Text {
          Layout.fillWidth: true
          Layout.maximumHeight: Style.space(44)
          visible: root.mode === "actions"
          textFormat: Text.PlainText
          text: root.selectedText !== "" ? root.selectedText
            : root.stagedImage ? "Screenshot from the clipboard - pick an action and the model reads it."
            : "No text selected - type an instruction and press Enter."
          color: root.foreground
          opacity: 0.6
          font.family: root.fontFamily
          font.pixelSize: Style.font.body
          wrapMode: Text.WordWrap
          maximumLineCount: 2
          elide: Text.ElideRight
        }

        Text {
          Layout.fillWidth: true
          visible: root.mode === "actions" && root.filtered.length > 0
          text: "Actions for selected text"
          color: root.foreground
          opacity: 0.75
          font.family: root.fontFamily
          font.pixelSize: Style.font.caption
          font.italic: true
        }

        ListView {
          id: actionList
          Layout.fillWidth: true
          Layout.fillHeight: true
          visible: root.mode === "actions"
          clip: true
          model: root.filtered
          boundsBehavior: Flickable.StopAtBounds
          spacing: Style.space(2)

          delegate: Rectangle {
            required property var modelData
            required property int index

            readonly property bool hot: index === root.selectedIndex

            width: actionList.width
            height: root.rowHeight
            radius: root.cornerRadius
            color: hot ? root.selectedBackground : "transparent"

            RowLayout {
              anchors.fill: parent
              anchors.leftMargin: Style.spacing.controlPaddingX
              anchors.rightMargin: Style.spacing.controlPaddingX
              spacing: Style.spacing.controlPaddingX

              Text {
                textFormat: Text.PlainText
                text: modelData.icon || ""
                color: hot ? root.selectedForeground : root.foreground
                opacity: 0.9
                font.family: root.fontFamily
                font.pixelSize: Style.font.title
                Layout.preferredWidth: Style.space(22)
                horizontalAlignment: Text.AlignHCenter
              }

              Text {
                textFormat: Text.PlainText
                text: modelData.label || ""
                color: hot ? root.selectedForeground : root.foreground
                font.family: root.fontFamily
                font.pixelSize: Style.font.title
                elide: Text.ElideRight
                Layout.fillWidth: true
              }

              Text {
                visible: index < 9
                textFormat: Text.PlainText
                text: "Ctrl+" + (index + 1)
                color: hot ? root.selectedForeground : root.foreground
                opacity: 0.45
                font.family: root.fontFamily
                font.pixelSize: Style.font.caption
              }
            }

            MouseArea {
              anchors.fill: parent
              hoverEnabled: true
              cursorShape: Qt.PointingHandCursor
              onContainsMouseChanged: if (containsMouse) root.selectedIndex = index
              onClicked: {
                root.selectedIndex = index
                root.runAction(modelData.id)
              }
            }
          }

          Text {
            anchors.centerIn: parent
            width: parent.width
            visible: root.filtered.length === 0 && root.filterText.trim() !== ""
            textFormat: Text.PlainText
            text: "Press Enter to apply “" + root.filterText.trim() + "”"
            color: root.foreground
            opacity: 0.7
            font.family: root.fontFamily
            font.pixelSize: Style.font.body
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.WordWrap
          }
        }

        // Result pane.
        Flickable {
          id: resultPane
          Layout.fillWidth: true
          Layout.fillHeight: true
          visible: root.mode === "result"
          clip: true
          contentWidth: width
          contentHeight: resultCol.implicitHeight
          boundsBehavior: Flickable.StopAtBounds

          Column {
            id: resultCol
            width: resultPane.width
            spacing: Style.space(6)

          Text {
            id: resultBody
            visible: root.busy || root.options.length < 2
            // Marks what the last step changed in its own input.
            // A copy-mode answer to someone's post is new text, not an edit.
            readonly property string diff: root.busy || !root.lastStep
              || root.actionOutput(root.lastStep.action) === "copy"
              || root.lastStep.input === "" ? ""
              : root.diffHtml(root.lastStep.input, root.resultText)
            width: resultPane.width
            textFormat: diff !== "" ? Text.RichText : Text.PlainText
            text: root.busy ? "Working…" : (diff !== "" ? diff : root.resultText)
            color: root.foreground
            font.family: root.fontFamily
            font.pixelSize: Style.font.body
            wrapMode: Text.WordWrap
          }

          // One card per draft: click or Ctrl+N copies it, Up/Down picks.
          Repeater {
            model: root.busy ? [] : root.options
            delegate: Rectangle {
              required property var modelData
              required property int index
              readonly property bool hot: index === root.optionIndex
              width: resultCol.width
              height: optionText.implicitHeight + Style.spacing.controlPaddingY * 2
              radius: root.cornerRadius
              color: hot ? root.selectedBackground : "transparent"
              border.width: 1
              border.color: Qt.rgba(root.foreground.r, root.foreground.g, root.foreground.b, hot ? 0.5 : 0.2)

              RowLayout {
                anchors.fill: parent
                anchors.leftMargin: Style.spacing.controlPaddingX
                anchors.rightMargin: Style.spacing.controlPaddingX
                spacing: Style.spacing.controlPaddingX

                Text {
                  id: optionText
                  Layout.fillWidth: true
                  textFormat: Text.PlainText
                  text: modelData
                  color: hot ? root.selectedForeground : root.foreground
                  font.family: root.fontFamily
                  font.pixelSize: Style.font.body
                  wrapMode: Text.WordWrap
                }

                Text {
                  visible: index < 9
                  textFormat: Text.PlainText
                  text: "Ctrl+" + (index + 1)
                  color: hot ? root.selectedForeground : root.foreground
                  opacity: 0.45
                  font.family: root.fontFamily
                  font.pixelSize: Style.font.caption
                }
              }

              MouseArea {
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onContainsMouseChanged: if (containsMouse) root.optionIndex = index
                onClicked: root.copyOption(index)
              }
            }
          }
          }
        }

        Text {
          Layout.fillWidth: true
          visible: root.mode === "result" && !root.busy && root.errorText !== ""
          textFormat: Text.PlainText
          // "note:" lines (e.g. the fallback answered) are hints, not errors.
          readonly property bool isNote: root.errorText.indexOf("note:") === 0
          text: isNote ? root.errorText.slice(5).trim() : root.errorText
          color: isNote ? root.foreground : Color.urgent
          opacity: isNote ? 0.6 : 1
          font.family: root.fontFamily
          font.pixelSize: Style.font.caption
          wrapMode: Text.WordWrap
          maximumLineCount: 4
          elide: Text.ElideRight
        }

        // Variants re-run the first action with extra direction (reply tones).
        Flow {
          readonly property var variants: root.steps.length > 0 ? root.actionVariants(root.steps[0].action) : []
          Layout.fillWidth: true
          visible: root.mode === "result" && root.resultText !== "" && variants.length > 0
          spacing: Style.space(4)
          Repeater {
            model: parent.variants
            delegate: Button {
              required property var modelData
              text: modelData.label
              fontSize: Style.font.caption
              bordered: true
              foreground: Color.accent
              opacity: root.busy ? 0.5 : 1
              onClicked: root.runVariant(modelData)
            }
          }
        }

        // Follow-ups run an action on the current result.
        Flow {
          Layout.fillWidth: true
          visible: root.mode === "result" && root.resultText !== ""
          spacing: Style.space(4)
          Repeater {
            model: root.allActions
            delegate: Button {
              required property var modelData
              text: (modelData.icon ? modelData.icon + " " : "") + modelData.label
              fontSize: Style.font.caption
              bordered: true
              foreground: root.foreground
              opacity: root.busy ? 0.5 : 1
              onClicked: root.followUp(modelData.id)
            }
          }
        }

        TextField {
          id: refineInput
          Layout.fillWidth: true
          visible: root.mode === "result"
          focus: root.mode === "result"
          placeholderText: root.resultText !== ""
            ? "Anything else? Type an instruction, Enter to apply"
            : "Esc to go back"
          font.family: root.fontFamily
          foreground: root.foreground
          Keys.priority: Keys.BeforeItem
          Keys.onPressed: function(event) {
            var ctrl = (event.modifiers & Qt.ControlModifier) !== 0
            if (event.key === Qt.Key_Escape) {
              root.backToActions()
              event.accepted = true
            } else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
              if (refineInput.text.trim() !== "") root.refine(refineInput.text)
              else root.acceptResult()
              event.accepted = true
            } else if (ctrl && event.key === Qt.Key_R) {
              root.regenerate()
              event.accepted = true
            } else if (ctrl && event.key === Qt.Key_Z && refineInput.text === "") {
              root.undoStep()
              event.accepted = true
            } else if (root.options.length > 1 && (event.key === Qt.Key_Down || event.key === Qt.Key_Up)) {
              root.moveOption(event.key === Qt.Key_Down ? 1 : -1)
              event.accepted = true
            } else if (ctrl && root.options.length > 1 && event.key >= Qt.Key_1 && event.key <= Qt.Key_9) {
              root.copyOption(event.key - Qt.Key_1)
              event.accepted = true
            }
          }
        }

        // Footer.
        RowLayout {
          Layout.fillWidth: true
          spacing: Style.spacing.controlPaddingX

          Text {
            Layout.fillWidth: true
            textFormat: Text.PlainText
            text: root.mode === "result"
              ? (root.busy ? "" : (root.options.length > 1 ? "Ctrl+1-" + Math.min(root.options.length, 9) + " copy  ·  ↑↓ pick  ·  " : "")
                + (root.copyMode ? "Enter copy" : "Enter replace") + "  ·  Esc back")
              : "Enter to submit  ·  Esc to close"
            color: root.foreground
            opacity: 0.55
            font.family: root.fontFamily
            font.pixelSize: Style.font.caption
            elide: Text.ElideRight
          }

          Dropdown {
            visible: root.mode === "actions" && root.configModels.length > 0
            showLabel: false
            implicitWidth: Style.space(200)
            value: root.defaultModelId
            options: root.configModels.map(function(m) { return { value: String(m.id), label: String(m.label || m.id) } })
            foreground: root.foreground
            onChanged: function(value) { root.useModel(value) }
          }

          Button {
            visible: root.mode === "actions" && root.usesProfile
            text: "Profile"
            foreground: root.foreground
            onClicked: root.openProfile("actions")
          }

          Button {
            visible: root.mode === "actions"
            text: "Options"
            tooltipText: "Ctrl+,"
            foreground: root.foreground
            onClicked: root.openSettings()
          }

          Button {
            visible: root.mode === "result" && !root.busy && root.steps.length > 1
            text: "Undo"
            tooltipText: "Ctrl+Z"
            foreground: root.foreground
            onClicked: root.undoStep()
          }

          Button {
            visible: root.mode === "result" && !root.busy && root.steps.length > 0
            text: "Regenerate"
            tooltipText: "Ctrl+R"
            foreground: root.foreground
            onClicked: root.regenerate()
          }

          Button {
            visible: root.mode === "result" && !root.busy && root.resultText !== ""
            text: "Copy"
            selected: root.copyMode
            foreground: root.foreground
            accent: Color.accent
            onClicked: root.copyResult()
          }

          Button {
            visible: root.mode === "result" && !root.busy && root.resultText !== ""
            text: "Replace"
            selected: !root.copyMode
            foreground: root.foreground
            accent: Color.accent
            onClicked: root.replaceSelection()
          }
        }
      }
    }
  }
}