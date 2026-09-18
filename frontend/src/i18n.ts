import { useSessionStore, type Language } from "./stores/sessionStore";

const translations = {
  en: {
    "app.name": "NovelForge",
    "app.interventionToast": "New human intervention request",
    "nav.plotLines": "Plot lines",
    "projects.unknownGenre": "Unclassified",
    "genre.xuanhuan": "Xuanhuan",
    "genre.xianxia": "Xianxia",
    "genre.wuxia": "Wuxia",
    "genre.urban": "Urban",
    "genre.scifi": "Sci-fi",
    "genre.fantasy": "Fantasy",
    "genre.history": "Historical",
    "genre.mystery": "Mystery",
    "genre.romance": "Romance",
    "genre.game": "Game",
    "common.cancel": "Cancel",
    "common.retry": "Retry",
    "novel.untitled": "Untitled Novel",
    "boot.failed": "The local service is unreachable. Start NovelForge and try again.",
    "common.loading": "Loading",
    "common.unknown": "Unknown",
    "status.active": "Active",
    "status.pending": "Pending",
    "status.accepted": "Accepted",
    "status.observed": "Observed",
    "status.blocked": "Blocked",
    "status.locked": "Locked",
    "status.drafted": "Drafted",
    "status.draft": "Draft",
    "status.reviewing": "Reviewing",
    "status.verified": "Verified",
    "status.planned": "Planned",
    "status.drafting": "Drafting",
    "status.audited": "Audited",
    "status.revising": "Revising",
    "status.published": "Published",
    "status.completed": "Completed",
    "status.failed": "Failed",
    "status.canceled": "Canceled",
    "status.cancelled": "Canceled",
    "status.queued": "Queued",
    "status.retryQueued": "Retry queued",
    "status.running": "Running",
    "status.idle": "Idle",
    "status.connecting": "Connecting",
    "status.connected": "Connected",
    "status.reconnecting": "Reconnecting",
    "status.closed": "Closed",
    "status.unavailable": "Unavailable",
    "status.checking": "Checking",
    "status.ok": "OK",
    "status.error": "Error",
    "status.pass": "Pass",
    "status.revise": "Revise",
    "status.low": "Low",
    "status.medium": "Medium",
    "status.high": "High",
    "status.mainArc": "Main arc",
    "status.subplot": "Subplot",
    "status.auditPressure": "Audit pressure",
    "status.humanReview": "Human review",
    "status.falsePositive": "False positive",
    "status.confirmed": "Confirmed",
    "status.unconfirmed": "Unconfirmed",
    "status.unreviewed": "Unreviewed",
    "status.markedFalsePositive": "Marked false positive",
    "status.required": "Required",
    "status.optional": "Optional",
    "status.pauseForHuman": "Pause for human",
    "status.writeChapterAccepted": "Write chapter accepted",
    "status.mockChapterStarted": "Mock chapter started",
    "status.jobCompleted": "Job completed",
    "status.guarded": "Guarded",
    "saveState.saved": "Saved",
    "saveState.saving": "Saving",
    "saveState.dirty": "Unsaved",
    "scene.label": "Scene {index}",
    "scene.projection": "Projection",
    "scene.openingPack": "Opening pack",
    "dashboard.subtitle":
      "Scene drafting is paused at audit arbitration while the accepted timeline remains protected from unsupported character knowledge.",
    "dashboard.seedProjection": "Seed the local demo to load the persisted arbitration state.",
    "dashboard.defaultAction":
      "The observer flagged a premature revelation about the ember vein. Arbiter is holding acceptance until the scene cites a prior discovery or rewrites the beat.",
    "dashboard.persistedWorkflow": "persisted workflow",
    "dashboard.waitingProjection": "waiting for projection",
    "dashboard.projectionUnavailable": "Projection unavailable",
    "dashboard.loadingProjection": "Loading projection",
    "dashboard.noFatalDetail": "The current persisted projection has no fatal blocker to display.",
    "dashboard.offlineDetail": "Run demo seed or check the local API before opening review evidence.",
    "dashboard.waitingEvidence": "Waiting for persisted blocker evidence from the local backend.",
    "dashboard.projectionCurrent": "Projection state is current",
    "dashboard.noProjection": "No projection",
    "dashboard.factDetail":
      "Accepted into the chapter projection and available for downstream drafting.",
    "dashboard.offlineFacts": "Run demo seed or check the local API before accepting downstream facts.",
    "dashboard.waitingReadModel": "Waiting for persisted read-model data from the local backend.",
    "dashboard.readModelUnavailable": "Read model unavailable",
    "dashboard.readModelUnavailableWithMessage": "Read model unavailable: {message}",
    "editor.kicker": "Drafting desk",
    "editor.description": "is staged for guarded revision before review arbitration.",
    "editor.selectNovelFirst": "Create or select a novel before drafting.",
    "editor.demo.chapterSeven.title": "Chapter 7: The Debt Furnace",
    "editor.demo.openingPack.summary": "Recap and accepted premise constraints are sealed.",
    "editor.demo.sceneOne.title": "Scene one",
    "editor.demo.sceneOne.summary": "Outer sect pressure and debt terms land cleanly.",
    "editor.demo.sceneTwo.title": "Scene two",
    "editor.demo.sceneTwo.summary": "Observer marks a tone drift but no fatal conflict.",
    "editor.demo.sceneThree.title": "Scene three",
    "editor.demo.sceneThree.summary": "Knowledge leak requires rewrite or accepted evidence.",
    "editor.demo.sceneFour.title": "Scene four",
    "editor.demo.sceneFour.summary": "Waiting for scene three arbitration.",
    "editor.draftChangedElsewhere": "Draft changed elsewhere. Reload the scene before saving again.",
    "editor.autosaveUnavailable": "Unable to autosave draft.",
    "editor.startJobUnavailable": "Unable to start chapter writing job.",
    "editor.workbenchSnapshotUnavailable":
      "The workbench snapshot is unavailable for this novel. Please check that the local service is running.",
    "editor.readinessUnavailable": "Unable to verify creation readiness.",
    "editor.providerTimedOutHint":
      "Provider timed out. Retry the job, or keep editing while provider health is checked.",
    "editor.nonJsonHint": "Model returned non-JSON output. Retry the job or switch the provider route in Settings.",
    "editor.submitRecoveryHint": "Retry the job after checking provider health and local draft state.",
    "editor.newChapter": "New chapter",
    "editor.chapterCreating": "Creating...",
    "editor.chapterCreated": "Chapter {number} created.",
    "editor.chapterCreateFailed": "Failed to create chapter.",
    "editor.publishSnapshot": "Publish snapshot",
    "editor.chapterSnapshotPublished": "Chapter {number} snapshot published.",
    "editor.chapterSnapshotPublishFailed": "Failed to publish chapter snapshot.",
    "editor.deleteChapter": "Delete chapter",
    "editor.deleteChapterConfirm":
      "Delete chapter {number} \"{title}\"? Its snapshots and deviation records will be removed as well. This action cannot be undone.",
    "editor.chapterDeleted": "Chapter {number} deleted.",
    "editor.chapterDeleteFailed": "Failed to delete chapter.",
    "panel.unavailableTitle": "This panel is temporarily unavailable",
    "panel.unavailableDetail":
      "Other areas still work. Retry to recover this panel.",
    "panel.retry": "Retry",
    "page.unavailableTitle": "This page is temporarily unavailable",
    "page.unavailableDetail":
      "Other workspaces still work. Switch pages, refresh, or retry.",
    "editor.newChapterDefaultTitle": "Chapter {number}",
    "plot.kicker": "Plot operations",
    "plot.description":
      "Track promises, dependencies, and scene acceptance before downstream chapter drafting.",
    "plot.lineSummary": "{kind} line, forget risk {risk}.",
    "plot.ruleProjectionFacts": "Facts must exist in projection",
    "plot.ruleVisibleMovement": "Promises need visible movement",
    "plot.ruleBlockedScenes": "Blocked scenes stop later beats",
    "review.description":
      "Fatal findings block acceptance until the draft either cites accepted evidence or rewrites the unsupported beat.",
    "review.repairInEditor": "Repair in editor",
    "review.waitingRiskData": "Waiting for review data before scoring fatal risk.",
    "review.finalVerdictSummary": "Final verdict: {verdict}. Fatal findings: {fatalFindings}.",
    "review.rewriteUnsupportedKnowledge": "Rewrite unsupported knowledge as suspicion",
    "review.rewriteUnsupportedKnowledgeDetail":
      "Replace Mei's direct statement about the sealed ember vein with a grounded inference from accepted furnace debt rumors, then resubmit the chapter for arbitration.",
    "category.secretLeak": "Secret leak",
    "category.hiddenKnowledge": "Hidden knowledge",
    "settings.kicker": "Workbench controls",
    "settings.description":
      "Provider health and automation gates stay visible without exposing secret material.",
    "settings.providerSetup": "Provider setup",
    "settings.providerKind": "Provider kind",
    "settings.allowLocalProvider": "Allow local provider URL",
    "settings.saveProvider": "Save provider",
    "settings.checkProvider": "Check provider",
    "settings.realProviderCheck": "Run real provider check",
    "settings.providerStatus": "Provider status",
    "settings.providerUnavailable": "Provider state unavailable.",
    "settings.providerLoading": "Loading provider state.",
    "settings.providerConfigured": "Configured provider: {provider}. Review calls use guarded retries.",
    "settings.credentialMissing": "No API key is configured for this provider.",
    "settings.guardedDraftingDetail":
      "Guarded drafting requires review acceptance before downstream scenes unlock.",
    "settings.runtimeTelemetry": "Runtime telemetry",
    "settings.noOperations": "No operations have been recorded yet.",
    "settings.selectNovelBeforeExporting": "Select a novel before exporting.",
    "settings.providerHealthFailed": "Provider health failed.",
    "settings.providerHealthFailedWithMessage": "Provider health failed: {message}",
    "settings.realProviderCheckPassed": "Real provider check passed",
    "settings.realProviderCheckFailed": "Real provider check failed",
    "settings.realProviderCheckFailedWithMessage": "Real provider check failed: {message}",
    "settings.providerSaveFailed": "Provider save failed.",
    "settings.providerSaveFailedWithMessage": "Provider save failed: {message}",
    "settings.providerRecoveryReady": "Provider recovery check passed.",
    "settings.providerRecoveryNeedsAction": "Provider recovery needs user action.",
    "settings.providerRecoveryFailed": "Provider recovery failed.",
    "settings.providerRecoveryFailedWithMessage": "Provider recovery failed: {message}",
    "settings.backupRestoreDetail":
      "Backup restore checks preserve the current database until the backup manifest and SQLite copy pass validation.",
    "component.sceneBoard": "Scene board",
    "component.acceptancePipeline": "Chapter acceptance pipeline",
    "component.riskScoreAria": "{label} score {score}",
    "component.fatalEvidence": "Fatal finding evidence",
    "component.noFatalAuditFinding": "No fatal audit finding",
    "component.noFatalEvidence": "The current persisted read model has no fatal evidence to display.",
    "component.waitingAuditEvidence": "Waiting for persisted audit evidence from the local backend.",
    "component.loadProjectionBeforeRecommendations":
      "Load or seed the persisted demo projection before accepting audit recommendations.",
    "status.hidden": "Hidden",
    "status.paused": "Paused",
    "status.archived": "Archived",
    "status.autoContinue": "Auto continue",
    "status.autoReview": "Auto review",
    "status.escalateAudit": "Escalate audit",
    // BIZ-13：文案审计补齐的 key（AppShell / AgentChatPanel / StreamingManuscriptPanel）。
    "app.notifications": "Notifications",
    "app.dismissNotification": "Dismiss notification",
    "agent.you": "You",
    "agent.director": "Director",
    "agent.avatarUser": "Me",
    "agent.avatarAgent": "D",
    "agent.followUpQuestions": "A few things I need from you next: {questions}",
    "agent.followUpSeparator": "; ",
    "agent.stageHowToStart": "How to start",
    "agent.stageSetup": "Getting ready",
    "agent.startChoicePrompt": "How would you like to start this book?",
    "agent.startFromScratch": "Start from scratch",
    "agent.startFromScratchDesc": "Build from genre, protagonist, and core conflict",
    "agent.startContinueExisting": "Continue existing content",
    "agent.startContinueExistingDesc": "Plan and write based on the existing manuscript",
    "agent.startImportMaterial": "Import settings or chapters",
    "agent.startImportMaterialDesc": "Organize existing settings, chapters, or material first",
    "agent.setupPrompt":
      "Before we start, let's agree on the pace: focus on the essentials first, or work through the settings in detail?",
    "agent.setupFocused": "Focused",
    "agent.setupFocusedDesc": "Settle genre, protagonist, and core conflict first",
    "agent.setupDetailed": "Detailed",
    "agent.setupDetailedDesc": "Go through worldbuilding, characters, and plotlines one by one",
    "agent.requireStartChoice": "Choose how to start the book first.",
    "agent.requireSetupChoice": "Choose a communication style first.",
    "agent.inputHintContinue": "Paste a summary of the previous text or an existing chapter",
    "agent.inputHintImport": "Paste settings, snippets, or chapter material",
    "agent.inputHintDefault": "Type a command or discuss with the Agent",
    "agent.panelTitle": "Director chat",
    "agent.panelSubtitle": "Director handles the conversation; internal agents do the execution",
    "agent.decisionModeLabel": "Decision mode: {mode}",
    "agent.decisionAutoProgress": "You decide everything that follows",
    "agent.decisionAskEachTime": "Confirm each item",
    "agent.decisionKeyPoints": "Ask me at key points",
    "agent.jobQueued": "Task queued",
    "agent.jobBlocked": "Waiting for confirmation",
    "agent.jobRunning": "Running",
    "agent.executionWaiting": "Running · waiting for the next stage",
    "agent.internalCollaboration": "Internal team",
    "agent.closeRoster": "Close agent status panel",
    "agent.messagesAria": "Messages",
    "agent.loadingMessages": "Loading messages",
    "agent.typing": "Typing",
    "agent.directorExecuting": "Director is running the current task",
    "agent.thinking": "Thinking",
    "agent.submittingAction": "Submitting...",
    "agent.quotedRevision": "Quoted for revision: {quote}",
    "agent.clearQuotedRevision": "Clear quoted revision",
    "agent.quotedRevisionPlaceholder": "Type a revision instruction for the quote",
    "agent.send": "Send",
    "manuscript.awaitingGeneration": "Waiting for chapter generation",
    "manuscript.emptyBody": "No chapter text yet. Generate a chapter first.",
    "manuscript.previewLabel": "Manuscript preview",
    "manuscript.legendFatal": "Fatal conflict",
    "manuscript.legendWarning": "Warning",
    "manuscript.legendWorldRule": "World rule",
    "manuscript.legendSuggestion": "Suggestion",
    "manuscript.tabsAria": "Manuscript preview tabs",
    "manuscript.tabManuscript": "Manuscript",
    "manuscript.tabWorldRules": "World rules",
    "manuscript.interrupted": "Generation interrupted. Waiting for revision results.",
    "manuscript.interruptionDetail": "{reason} · at position {position}",
    "manuscript.manuscriptAria": "Manuscript",
    "manuscript.loadingManuscript": "Loading manuscript",
    "manuscript.breakable": "Breakable",
    "manuscript.notBreakable": "Unbreakable",
    "manuscript.noWorldRules": "No world rules are bound to this chapter",
    "manuscript.annotationDialogAria": "Annotation details",
    "manuscript.quoteAnnotation": "Quote annotation {id}",
    "manuscript.quoteAndRevise": "Quote and revise",
    "dossier.snapshot": "Dossier snapshot",
  },
  zh: {
    "app.name": "NovelForge",
    "app.interventionToast": "新的人工介入请求",
    "nav.plotLines": "故事线",
    "projects.unknownGenre": "未分类",
    "genre.xuanhuan": "玄幻",
    "genre.xianxia": "仙侠",
    "genre.wuxia": "武侠",
    "genre.urban": "都市",
    "genre.scifi": "科幻",
    "genre.fantasy": "奇幻",
    "genre.history": "历史",
    "genre.mystery": "悬疑",
    "genre.romance": "言情",
    "genre.game": "游戏",
    "common.cancel": "取消",
    "common.retry": "重试",
    "novel.untitled": "未命名小说",
    "boot.failed": "本地服务不可用，请启动 NovelForge 后重试。",
    "common.loading": "加载中",
    "common.unknown": "未知",
    "status.active": "活跃",
    "status.pending": "待处理",
    "status.accepted": "已接受",
    "status.observed": "已观察",
    "status.blocked": "已阻断",
    "status.locked": "已锁定",
    "status.drafted": "已起草",
    "status.draft": "草稿",
    "status.reviewing": "审校中",
    "status.verified": "已校验",
    "status.planned": "已规划",
    "status.drafting": "起草中",
    "status.audited": "已审计",
    "status.revising": "修订中",
    "status.published": "已发布",
    "status.completed": "已完成",
    "status.failed": "失败",
    "status.canceled": "已取消",
    "status.cancelled": "已取消",
    "status.queued": "排队中",
    "status.retryQueued": "等待重试",
    "status.running": "运行中",
    "status.idle": "空闲",
    "status.connecting": "连接中",
    "status.connected": "已连接",
    "status.reconnecting": "重连中",
    "status.closed": "已关闭",
    "status.unavailable": "不可用",
    "status.checking": "检查中",
    "status.ok": "正常",
    "status.error": "错误",
    "status.pass": "通过",
    "status.revise": "需修订",
    "status.low": "低",
    "status.medium": "中",
    "status.high": "高",
    "status.mainArc": "主线",
    "status.subplot": "支线",
    "status.auditPressure": "审计压力",
    "status.humanReview": "人工复核",
    "status.falsePositive": "误报",
    "status.confirmed": "已确认",
    "status.unconfirmed": "未确认",
    "status.unreviewed": "未审核",
    "status.markedFalsePositive": "已标记误报",
    "status.required": "必需",
    "status.optional": "可选",
    "status.pauseForHuman": "等待人工处理",
    "status.writeChapterAccepted": "已接受章节写作",
    "status.mockChapterStarted": "模拟写作已开始",
    "status.jobCompleted": "任务已完成",
    "status.guarded": "受控",
    "saveState.saved": "已保存",
    "saveState.saving": "保存中",
    "saveState.dirty": "未保存",
    "scene.label": "第 {index} 场",
    "scene.projection": "场景分析",
    "scene.openingPack": "开篇设定",
    "dashboard.subtitle": "起草已暂停，等待审稿仲裁。已通过的内容受到保护，防止角色获取无依据的信息。",
    "dashboard.seedProjection": "加载演示数据，恢复仲裁状态。",
    "dashboard.defaultAction": "审计器检测到烬脉信息过早暴露。在引用已有发现或重写该情节之前，仲裁暂缓通过。",
    "dashboard.persistedWorkflow": "已保存的工作流",
    "dashboard.waitingProjection": "等待分析...",
    "dashboard.projectionUnavailable": "分析数据不可用",
    "dashboard.loadingProjection": "正在分析...",
    "dashboard.noFatalDetail": "当前没有致命阻断项。",
    "dashboard.offlineDetail": "请先加载演示数据或检查本地 API，再查看审稿证据。",
    "dashboard.waitingEvidence": "等待后端返回阻断证据...",
    "dashboard.projectionCurrent": "分析状态已更新",
    "dashboard.noProjection": "暂无分析数据",
    "dashboard.factDetail": "已写入章节记录，可供后续起草引用。",
    "dashboard.offlineFacts": "请先加载演示数据或检查本地 API，再确认后续内容。",
    "dashboard.waitingReadModel": "等待后端返回故事数据...",
    "dashboard.readModelUnavailable": "故事数据不可用",
    "dashboard.readModelUnavailableWithMessage": "故事数据不可用：{message}",
    "editor.kicker": "起草工作台",
    "editor.description": "处于受控修订模式，等待审稿仲裁。",
    "editor.selectNovelFirst": "请先创建或选择小说后再起草。",
    "editor.demo.chapterSeven.title": "第七章：债炉",
    "editor.demo.openingPack.summary": "前情回顾与已确认的约束条件已锁定。",
    "editor.demo.sceneOne.title": "场景一",
    "editor.demo.sceneOne.summary": "外门弟子的压力与债务条款已明确展开。",
    "editor.demo.sceneTwo.title": "场景二",
    "editor.demo.sceneTwo.summary": "审计器标记了语气偏移，但无致命冲突。",
    "editor.demo.sceneThree.title": "场景三",
    "editor.demo.sceneThree.summary": "存在信息泄露，需重写或引用已确认的证据。",
    "editor.demo.sceneFour.title": "场景四",
    "editor.demo.sceneFour.summary": "等待场景三的仲裁结果。",
    "editor.draftChangedElsewhere": "草稿已在别处变更。请重新加载场景后再保存。",
    "editor.autosaveUnavailable": "无法自动保存草稿。",
    "editor.startJobUnavailable": "无法启动章节写作任务。",
    "editor.workbenchSnapshotUnavailable":
      "当前小说的工作台快照不可用，请检查本地服务是否在运行。",
    "editor.readinessUnavailable": "暂时无法确认创作就绪状态。",
    "editor.providerTimedOutHint": "AI 服务响应超时。请重试任务，或继续编辑草稿。",
    "editor.nonJsonHint": "模型返回了非 JSON 格式的输出。请重试任务，或在设置中更换服务。",
    "editor.submitRecoveryHint": "请先检查服务状态和本地草稿，再重试任务。",
    "editor.newChapter": "新建章节",
    "editor.chapterCreating": "创建中...",
    "editor.chapterCreated": "已创建第 {number} 章。",
    "editor.chapterCreateFailed": "创建章节失败。",
    "editor.publishSnapshot": "发布快照",
    "editor.chapterSnapshotPublished": "第 {number} 章快照已发布。",
    "editor.chapterSnapshotPublishFailed": "发布章节快照失败。",
    "editor.deleteChapter": "删除章节",
    "editor.deleteChapterConfirm":
      "确定删除“第 {number} 章「{title}」”吗？该章节的快照与偏差记录将一并删除，此操作不可撤销。",
    "editor.chapterDeleted": "已删除第 {number} 章。",
    "editor.chapterDeleteFailed": "删除章节失败。",
    "panel.unavailableTitle": "该面板暂时不可用",
    "panel.unavailableDetail": "其他区域仍可继续使用，可点击重试恢复该面板。",
    "panel.retry": "重试",
    "page.unavailableTitle": "当前页面暂时不可用",
    "page.unavailableDetail": "其他工作区仍可继续使用。请切换页面、刷新后重试，或点击重试。",
    "editor.newChapterDefaultTitle": "第 {number} 章",
    "plot.kicker": "故事线管理",
    "plot.description": "追踪承诺、依赖关系与场景接受状态，为后续章节起草做准备。",
    "plot.lineSummary": "{kind}，遗忘风险：{risk}",
    "plot.ruleProjectionFacts": "内容必须记录在当前分析中",
    "plot.ruleVisibleMovement": "承诺需要有可见的推进",
    "plot.ruleBlockedScenes": "被阻断的场景会暂停后续情节",
    "review.description": "致命问题将阻止通过，直到草稿引用已确认的证据或重写无依据的情节。",
    "review.repairInEditor": "在编辑器中修复",
    "review.waitingRiskData": "等待审稿数据以评估致命风险...",
    "review.finalVerdictSummary": "最终结论：{verdict}，致命问题：{fatalFindings} 项",
    "review.rewriteUnsupportedKnowledge": "将无依据的信息改写为推测",
    "review.rewriteUnsupportedKnowledgeDetail":
      "将梅对封印烬脉的直接陈述，替换为基于已确认的炉债传闻的合理推测，然后重新提交章节仲裁。",
    "category.secretLeak": "秘密泄漏",
    "category.hiddenKnowledge": "隐藏知识",
    "settings.kicker": "工作台设置",
    "settings.description": "AI 服务健康状态和自动化开关可见，密钥信息不会暴露。",
    "settings.providerSetup": "AI 服务配置",
    "settings.providerKind": "服务类型",
    "settings.allowLocalProvider": "允许本地服务地址",
    "settings.saveProvider": "保存配置",
    "settings.checkProvider": "检测连接",
    "settings.realProviderCheck": "真实 API 检测",
    "settings.providerStatus": "服务状态",
    "settings.providerUnavailable": "服务状态不可用。",
    "settings.providerLoading": "正在加载服务状态...",
    "settings.providerConfigured": "当前服务：{provider}。审稿调用使用受控重试。",
    "settings.credentialMissing": "尚未配置 API 密钥。",
    "settings.guardedDraftingDetail": "受控起草模式要求审稿通过后才能解锁后续场景。",
    "settings.runtimeTelemetry": "运行数据",
    "settings.noOperations": "暂无操作记录。",
    "settings.selectNovelBeforeExporting": "请先选择要导出的作品。",
    "settings.providerHealthFailed": "服务健康检查失败。",
    "settings.providerHealthFailedWithMessage": "服务健康检查失败：{message}",
    "settings.realProviderCheckPassed": "真实 API 检测通过",
    "settings.realProviderCheckFailed": "真实 API 检测失败",
    "settings.realProviderCheckFailedWithMessage": "真实 API 检测失败：{message}",
    "settings.providerSaveFailed": "配置保存失败。",
    "settings.providerSaveFailedWithMessage": "配置保存失败：{message}",
    "settings.providerRecoveryReady": "服务恢复检查已通过。",
    "settings.providerRecoveryNeedsAction": "服务恢复需要手动处理。",
    "settings.providerRecoveryFailed": "服务恢复失败。",
    "settings.providerRecoveryFailedWithMessage": "服务恢复失败：{message}",
    "settings.backupRestoreDetail":
      "备份恢复检查会保留当前数据库，等备份清单与 SQLite 副本通过校验后再执行。",
    "component.sceneBoard": "场景看板",
    "component.acceptancePipeline": "章节验收流水线",
    "component.riskScoreAria": "{label}：{score} 分",
    "component.fatalEvidence": "致命问题证据",
    "component.noFatalAuditFinding": "无致命问题",
    "component.noFatalEvidence": "当前没有可显示的致命证据。",
    "component.waitingAuditEvidence": "等待后端返回审计证据...",
    "component.loadProjectionBeforeRecommendations": "请先加载演示数据，再查看审计建议。",
    "status.hidden": "暗线",
    "status.paused": "已暂停",
    "status.archived": "已归档",
    "status.autoContinue": "自动继续",
    "status.autoReview": "自动审核",
    "status.escalateAudit": "升级审计",
    // BIZ-13：文案审计补齐的 key（AppShell / AgentChatPanel / StreamingManuscriptPanel）。
    "app.notifications": "通知",
    "app.dismissNotification": "关闭通知",
    "agent.you": "我",
    "agent.director": "Director",
    "agent.avatarUser": "我",
    "agent.avatarAgent": "编",
    "agent.followUpQuestions": "接下来需要你补充：{questions}",
    "agent.followUpSeparator": "；",
    "agent.stageHowToStart": "如何开始",
    "agent.stageSetup": "开书准备",
    "agent.startChoicePrompt": "这本书你想怎么开始？",
    "agent.startFromScratch": "从零开书",
    "agent.startFromScratchDesc": "从题材、主角和核心冲突开始搭建",
    "agent.startContinueExisting": "续写已有内容",
    "agent.startContinueExistingDesc": "基于已有正文继续规划和写作",
    "agent.startImportMaterial": "导入设定或章节",
    "agent.startImportMaterialDesc": "先整理已有设定、章节或素材",
    "agent.setupPrompt": "开书前我先确认沟通节奏：你想先抓重点，还是把设定拆细聊清楚？",
    "agent.setupFocused": "重点沟通",
    "agent.setupFocusedDesc": "先定题材、主角和核心冲突",
    "agent.setupDetailed": "详细沟通",
    "agent.setupDetailedDesc": "逐项拆世界观、人设和剧情线",
    "agent.requireStartChoice": "请先选择开书方式。",
    "agent.requireSetupChoice": "请先选择沟通方式。",
    "agent.inputHintContinue": "输入前文摘要或粘贴已有章节",
    "agent.inputHintImport": "粘贴设定、片段或章节材料",
    "agent.inputHintDefault": "输入指令或与 Agent 讨论",
    "agent.panelTitle": "Director 对话",
    "agent.panelSubtitle": "Director 统一沟通，内部 Agent 负责执行",
    "agent.decisionModeLabel": "决策方式：{mode}",
    "agent.decisionAutoProgress": "后续全由你决策",
    "agent.decisionAskEachTime": "逐项确认",
    "agent.decisionKeyPoints": "关键节点再问我",
    "agent.jobQueued": "任务已排队",
    "agent.jobBlocked": "等待确认",
    "agent.jobRunning": "正在执行",
    "agent.executionWaiting": "正在执行 · 等待下一阶段",
    "agent.internalCollaboration": "内部协作",
    "agent.closeRoster": "关闭 Agent 状态面板",
    "agent.messagesAria": "消息",
    "agent.loadingMessages": "消息加载中",
    "agent.typing": "正在输入",
    "agent.directorExecuting": "Director 正在执行当前任务",
    "agent.thinking": "思考中",
    "agent.submittingAction": "正在提交...",
    "agent.quotedRevision": "引用返修：{quote}",
    "agent.clearQuotedRevision": "清除引用返修",
    "agent.quotedRevisionPlaceholder": "输入引用返修指令",
    "agent.send": "发送",
    "manuscript.awaitingGeneration": "等待生成章节",
    "manuscript.emptyBody": "还没有章节正文，先生成一章。",
    "manuscript.previewLabel": "正文预览",
    "manuscript.legendFatal": "致命矛盾",
    "manuscript.legendWarning": "警告",
    "manuscript.legendWorldRule": "世界规则",
    "manuscript.legendSuggestion": "建议",
    "manuscript.tabsAria": "正文预览标签",
    "manuscript.tabManuscript": "正文",
    "manuscript.tabWorldRules": "世界规则",
    "manuscript.interrupted": "生成已中断，等待返修结果",
    "manuscript.interruptionDetail": "{reason} · 位置 {position}",
    "manuscript.manuscriptAria": "正文",
    "manuscript.loadingManuscript": "正文加载中",
    "manuscript.breakable": "可打破",
    "manuscript.notBreakable": "不可打破",
    "manuscript.noWorldRules": "本章暂无绑定世界规则",
    "manuscript.annotationDialogAria": "审查标记详情",
    "manuscript.quoteAnnotation": "引用 {id} 标记",
    "manuscript.quoteAndRevise": "引用并修改",
    "dossier.snapshot": "档案快照",
  },
} as const;

export type TranslationKey = keyof typeof translations.en;
export type TranslationParams = Record<string, string | number>;

const statusTranslationKeys: Record<string, TranslationKey> = {
  active: "status.active",
  pending: "status.pending",
  accepted: "status.accepted",
  observed: "status.observed",
  blocked: "status.blocked",
  locked: "status.locked",
  drafted: "status.drafted",
  draft: "status.draft",
  reviewing: "status.reviewing",
  verified: "status.verified",
  planned: "status.planned",
  drafting: "status.drafting",
  audited: "status.audited",
  revising: "status.revising",
  published: "status.published",
  completed: "status.completed",
  failed: "status.failed",
  canceled: "status.canceled",
  cancelled: "status.cancelled",
  queued: "status.queued",
  retry_queued: "status.retryQueued",
  running: "status.running",
  idle: "status.idle",
  connecting: "status.connecting",
  connected: "status.connected",
  reconnecting: "status.reconnecting",
  closed: "status.closed",
  unavailable: "status.unavailable",
  checking: "status.checking",
  ok: "status.ok",
  error: "status.error",
  pass: "status.pass",
  revise: "status.revise",
  low: "status.low",
  medium: "status.medium",
  high: "status.high",
  main_arc: "status.mainArc",
  subplot: "status.subplot",
  audit_pressure: "status.auditPressure",
  human_review: "status.humanReview",
  false_positive: "status.falsePositive",
  confirmed: "status.confirmed",
  unconfirmed: "status.unconfirmed",
  unreviewed: "status.unreviewed",
  marked_false_positive: "status.markedFalsePositive",
  required: "status.required",
  optional: "status.optional",
  pause_for_human: "status.pauseForHuman",
  needs_human_review: "status.humanReview",
  write_chapter_accepted: "status.writeChapterAccepted",
  mock_chapter_started: "status.mockChapterStarted",
  job_completed: "status.jobCompleted",
  guarded: "status.guarded",
  unknown: "common.unknown",
  // PlotLineKind / NovelStatus / RiskAction
  main: "status.mainArc",
  side: "status.subplot",
  hidden: "status.hidden",
  paused: "status.paused",
  archived: "status.archived",
  auto_continue: "status.autoContinue",
  auto_review: "status.autoReview",
  escalate_audit: "status.escalateAudit",
};

const saveStateTranslationKeys: Record<string, TranslationKey> = {
  saved: "saveState.saved",
  saving: "saveState.saving",
  dirty: "saveState.dirty",
};

const categoryTranslationKeys: Record<string, TranslationKey> = {
  secret_leak: "category.secretLeak",
  hidden_knowledge: "category.hiddenKnowledge",
};

// 小说题材（Novel.genre / GenreId）为自由字符串，后端当前使用 xuanhuan/xianxia 等
// 小写 key；此处收录常见取值，未知 key 回退显示原始值。
const genreTranslationKeys: Record<string, TranslationKey> = {
  xuanhuan: "genre.xuanhuan",
  xianxia: "genre.xianxia",
  wuxia: "genre.wuxia",
  urban: "genre.urban",
  scifi: "genre.scifi",
  fantasy: "genre.fantasy",
  history: "genre.history",
  mystery: "genre.mystery",
  romance: "genre.romance",
  game: "genre.game",
};

function normalizedValue(value: string): string {
  return value.trim().toLowerCase();
}

function humanizeValue(value: string): string {
  return value.replace(/[_-]+/g, " ").trim();
}

export function interpolate(template: string, params: TranslationParams = {}): string {
  return template.replace(/\{([A-Za-z0-9_]+)\}/g, (placeholder, key: string) => {
    // biome-ignore lint/suspicious/noPrototypeBuiltins: tsconfig lib 为 ES2020，无 Object.hasOwn
    if (Object.prototype.hasOwnProperty.call(params, key)) {
      return String(params[key]);
    }

    return placeholder;
  });
}

export function translate(
  language: Language,
  key: TranslationKey,
  params?: TranslationParams,
): string {
  const template = translations[language][key] ?? translations.en[key];
  return params ? interpolate(template, params) : template;
}

export function formatStatus(language: Language, value: string | undefined): string {
  if (!value) {
    return translate(language, "common.unknown");
  }

  const normalized = normalizedValue(value);
  if (!normalized) {
    return translate(language, "common.unknown");
  }

  const key = statusTranslationKeys[normalized];

  if (key) {
    return translate(language, key);
  }

  return humanizeValue(value);
}

export function formatCategory(language: Language, value: string | undefined): string {
  if (!value) {
    return translate(language, "common.unknown");
  }

  const normalized = normalizedValue(value);
  if (!normalized) {
    return translate(language, "common.unknown");
  }

  const key = categoryTranslationKeys[normalized];

  if (key) {
    return translate(language, key);
  }

  return humanizeValue(value);
}

/** 题材原始 key 转展示标签；未知值回退显示原 key。 */
export function formatGenre(language: Language, value: string | undefined): string {
  if (!value) {
    return translate(language, "projects.unknownGenre");
  }

  const normalized = normalizedValue(value);
  if (!normalized) {
    return translate(language, "projects.unknownGenre");
  }

  const key = genreTranslationKeys[normalized];

  if (key) {
    return translate(language, key);
  }

  return value.trim();
}

export function formatErrorDetail(error: unknown): string | null {
  if (!(error instanceof Error)) {
    return null;
  }

  const message = error.message.trim();
  if (!message) {
    return null;
  }

  const detailSeparator = " - ";
  const detailIndex = message.lastIndexOf(detailSeparator);
  if (detailIndex >= 0) {
    const detail = message.slice(detailIndex + detailSeparator.length).trim();
    return detail || message;
  }

  return message;
}

export function formatSaveState(language: Language, value: string): string {
  const normalized = normalizedValue(value);
  const key = saveStateTranslationKeys[normalized];

  if (key) {
    return translate(language, key);
  }

  return formatStatus(language, value);
}

export function formatSceneLabel(language: Language, index: number): string {
  return translate(language, "scene.label", { index });
}

export function useI18n() {
  const language = useSessionStore((state) => state.language);
  const setLanguage = useSessionStore((state) => state.setLanguage);

  return {
    language,
    setLanguage,
    toggleLanguage: () => setLanguage(language === "en" ? "zh" : "en"),
    t: (key: TranslationKey, params?: TranslationParams) => translate(language, key, params),
  };
}
