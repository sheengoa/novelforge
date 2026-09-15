import { describe, expect, it } from "vitest";
import { formatCategory, formatGenre, formatStatus, translate } from "./i18n";

describe("formatStatus", () => {
  it("translates PlotLineKind values to Chinese", () => {
    expect(formatStatus("zh", "main")).toBe("主线");
    expect(formatStatus("zh", "side")).toBe("支线");
    expect(formatStatus("zh", "hidden")).toBe("暗线");
  });

  it("translates NovelStatus paused/archived to Chinese", () => {
    expect(formatStatus("zh", "paused")).toBe("已暂停");
    expect(formatStatus("zh", "archived")).toBe("已归档");
  });

  it("translates RiskAction values to Chinese", () => {
    expect(formatStatus("zh", "auto_continue")).toBe("自动继续");
    expect(formatStatus("zh", "auto_review")).toBe("自动审核");
    expect(formatStatus("zh", "escalate_audit")).toBe("升级审计");
  });

  it("translates chapter status values to Chinese", () => {
    // 演示种子与 legacy 管线的章节状态取值（crates 内 grep 确认）。
    expect(formatStatus("zh", "draft")).toBe("草稿");
    expect(formatStatus("zh", "drafted")).toBe("已起草");
    expect(formatStatus("zh", "reviewing")).toBe("审校中");
    expect(formatStatus("zh", "verified")).toBe("已校验");
    expect(formatStatus("zh", "published")).toBe("已发布");
    expect(formatStatus("zh", "needs_human_review")).toBe("人工复核");
  });
});

describe("formatGenre", () => {
  it("translates known genre keys to Chinese", () => {
    expect(formatGenre("zh", "xuanhuan")).toBe("玄幻");
    expect(formatGenre("zh", "xianxia")).toBe("仙侠");
    expect(formatGenre("zh", "urban")).toBe("都市");
    expect(formatGenre("zh", "scifi")).toBe("科幻");
  });

  it("falls back to the raw key for unknown genres", () => {
    expect(formatGenre("zh", "Progression")).toBe("Progression");
  });

  it("returns the unclassified label for empty genres", () => {
    expect(formatGenre("zh", "")).toBe("未分类");
  });
});

describe("formatCategory", () => {
  it("translates known categories to Chinese", () => {
    expect(formatCategory("zh", "secret_leak")).toBe("秘密泄漏");
    expect(formatCategory("zh", "hidden_knowledge")).toBe("隐藏知识");
  });
});

describe("translate basic", () => {
  it("returns zh value for Chinese language", () => {
    expect(translate("zh", "common.cancel")).toBe("取消");
    expect(translate("zh", "status.drafting")).toBe("起草中");
  });

  it("has app.name key for both languages", () => {
    expect(translate("zh", "app.name")).toBeDefined();
    expect(translate("en", "app.name")).toBeDefined();
  });
});

describe("polished zh — nav and common", () => {
  it("nav.plotLines", () => {
    expect(translate("zh", "nav.plotLines")).toBe("故事线");
  });

  it("status keys", () => {
    expect(translate("zh", "status.retryQueued")).toBe("等待重试");
    expect(translate("zh", "status.pauseForHuman")).toBe("等待人工处理");
    expect(translate("zh", "status.writeChapterAccepted")).toBe("已接受章节写作");
    expect(translate("zh", "status.mockChapterStarted")).toBe("模拟写作已开始");
  });
});

describe("polished zh — scene", () => {
  it("scene keys", () => {
    expect(translate("zh", "scene.projection")).toBe("场景分析");
    expect(translate("zh", "scene.openingPack")).toBe("开篇设定");
  });
});

describe("polished zh — dashboard", () => {
  it("dashboard keys", () => {
    expect(translate("zh", "dashboard.subtitle")).toBe(
      "起草已暂停，等待审稿仲裁。已通过的内容受到保护，防止角色获取无依据的信息。"
    );
    expect(translate("zh", "dashboard.seedProjection")).toBe(
      "加载演示数据，恢复仲裁状态。"
    );
    expect(translate("zh", "dashboard.defaultAction")).toBe(
      "审计器检测到烬脉信息过早暴露。在引用已有发现或重写该情节之前，仲裁暂缓通过。"
    );
    expect(translate("zh", "dashboard.persistedWorkflow")).toBe("已保存的工作流");
    expect(translate("zh", "dashboard.waitingProjection")).toBe("等待分析...");
    expect(translate("zh", "dashboard.projectionUnavailable")).toBe("分析数据不可用");
    expect(translate("zh", "dashboard.loadingProjection")).toBe("正在分析...");
    expect(translate("zh", "dashboard.projectionCurrent")).toBe("分析状态已更新");
    expect(translate("zh", "dashboard.noProjection")).toBe("暂无分析数据");
    expect(translate("zh", "dashboard.noFatalDetail")).toBe("当前没有致命阻断项。");
    expect(translate("zh", "dashboard.offlineDetail")).toBe(
      "请先加载演示数据或检查本地 API，再查看审稿证据。"
    );
    expect(translate("zh", "dashboard.waitingEvidence")).toBe("等待后端返回阻断证据...");
    expect(translate("zh", "dashboard.factDetail")).toBe(
      "已写入章节记录，可供后续起草引用。"
    );
    expect(translate("zh", "dashboard.offlineFacts")).toBe(
      "请先加载演示数据或检查本地 API，再确认后续内容。"
    );
    expect(translate("zh", "dashboard.waitingReadModel")).toBe("等待后端返回故事数据...");
    expect(translate("zh", "dashboard.readModelUnavailable")).toBe("故事数据不可用");
    expect(translate("zh", "dashboard.readModelUnavailableWithMessage")).toBe(
      "故事数据不可用：{message}"
    );
  });
});

describe("polished zh — editor", () => {
  it("editor keys", () => {
    expect(translate("zh", "editor.kicker")).toBe("起草工作台");
    expect(translate("zh", "editor.description")).toBe(
      "处于受控修订模式，等待审稿仲裁。"
    );
    expect(translate("zh", "editor.demo.chapterSeven.title")).toBe("第七章：债炉");
    expect(translate("zh", "editor.demo.openingPack.summary")).toBe(
      "前情回顾与已确认的约束条件已锁定。"
    );
    expect(translate("zh", "editor.demo.sceneOne.summary")).toBe(
      "外门弟子的压力与债务条款已明确展开。"
    );
    expect(translate("zh", "editor.demo.sceneTwo.summary")).toBe(
      "审计器标记了语气偏移，但无致命冲突。"
    );
    expect(translate("zh", "editor.demo.sceneThree.summary")).toBe(
      "存在信息泄露，需重写或引用已确认的证据。"
    );
    expect(translate("zh", "editor.demo.sceneFour.summary")).toBe("等待场景三的仲裁结果。");
    expect(translate("zh", "editor.providerTimedOutHint")).toBe(
      "AI 服务响应超时。请重试任务，或继续编辑草稿。"
    );
    expect(translate("zh", "editor.nonJsonHint")).toBe(
      "模型返回了非 JSON 格式的输出。请重试任务，或在设置中更换服务。"
    );
    expect(translate("zh", "editor.submitRecoveryHint")).toBe(
      "请先检查服务状态和本地草稿，再重试任务。"
    );
  });
});

describe("polished zh — plot lines", () => {
  it("plot keys", () => {
    expect(translate("zh", "plot.kicker")).toBe("故事线管理");
    expect(translate("zh", "plot.description")).toBe(
      "追踪承诺、依赖关系与场景接受状态，为后续章节起草做准备。"
    );
    expect(translate("zh", "plot.lineSummary")).toBe("{kind}，遗忘风险：{risk}");
    expect(translate("zh", "plot.ruleProjectionFacts")).toBe("内容必须记录在当前分析中");
    expect(translate("zh", "plot.ruleVisibleMovement")).toBe("承诺需要有可见的推进");
    expect(translate("zh", "plot.ruleBlockedScenes")).toBe("被阻断的场景会暂停后续情节");
  });
});

describe("polished zh — review", () => {
  it("review keys", () => {
    expect(translate("zh", "review.description")).toBe(
      "致命问题将阻止通过，直到草稿引用已确认的证据或重写无依据的情节。"
    );
    expect(translate("zh", "review.repairInEditor")).toBe("在编辑器中修复");
    expect(translate("zh", "review.finalVerdictSummary")).toBe(
      "最终结论：{verdict}，致命问题：{fatalFindings} 项"
    );
    expect(translate("zh", "review.waitingRiskData")).toBe("等待审稿数据以评估致命风险...");
    expect(translate("zh", "review.rewriteUnsupportedKnowledge")).toBe(
      "将无依据的信息改写为推测"
    );
    expect(translate("zh", "review.rewriteUnsupportedKnowledgeDetail")).toBe(
      "将梅对封印烬脉的直接陈述，替换为基于已确认的炉债传闻的合理推测，然后重新提交章节仲裁。"
    );
  });
});

describe("polished zh — settings", () => {
  it("settings keys", () => {
    expect(translate("zh", "settings.kicker")).toBe("工作台设置");
    expect(translate("zh", "settings.description")).toBe(
      "AI 服务健康状态和自动化开关可见，密钥信息不会暴露。"
    );
    expect(translate("zh", "settings.providerSetup")).toBe("AI 服务配置");
    expect(translate("zh", "settings.providerKind")).toBe("服务类型");
    expect(translate("zh", "settings.allowLocalProvider")).toBe("允许本地服务地址");
    expect(translate("zh", "settings.saveProvider")).toBe("保存配置");
    expect(translate("zh", "settings.checkProvider")).toBe("检测连接");
    expect(translate("zh", "settings.realProviderCheck")).toBe("真实 API 检测");
    expect(translate("zh", "settings.providerStatus")).toBe("服务状态");
    expect(translate("zh", "settings.providerUnavailable")).toBe("服务状态不可用。");
    expect(translate("zh", "settings.providerLoading")).toBe("正在加载服务状态...");
    expect(translate("zh", "settings.providerConfigured")).toBe(
      "当前服务：{provider}。审稿调用使用受控重试。"
    );
    expect(translate("zh", "settings.credentialMissing")).toBe("尚未配置 API 密钥。");
    expect(translate("zh", "settings.guardedDraftingDetail")).toBe(
      "受控起草模式要求审稿通过后才能解锁后续场景。"
    );
    expect(translate("zh", "settings.runtimeTelemetry")).toBe("运行数据");
    expect(translate("zh", "settings.selectNovelBeforeExporting")).toBe("请先选择要导出的作品。");
    expect(translate("zh", "settings.noOperations")).toBe("暂无操作记录。");
    expect(translate("zh", "settings.providerHealthFailed")).toBe("服务健康检查失败。");
    expect(translate("zh", "settings.providerHealthFailedWithMessage")).toBe(
      "服务健康检查失败：{message}"
    );
    expect(translate("zh", "settings.realProviderCheckPassed")).toBe("真实 API 检测通过");
    expect(translate("zh", "settings.realProviderCheckFailed")).toBe("真实 API 检测失败");
    expect(translate("zh", "settings.realProviderCheckFailedWithMessage")).toBe(
      "真实 API 检测失败：{message}"
    );
    expect(translate("zh", "settings.providerSaveFailed")).toBe("配置保存失败。");
    expect(translate("zh", "settings.providerSaveFailedWithMessage")).toBe(
      "配置保存失败：{message}"
    );
    expect(translate("zh", "settings.providerRecoveryReady")).toBe("服务恢复检查已通过。");
    expect(translate("zh", "settings.providerRecoveryNeedsAction")).toBe(
      "服务恢复需要手动处理。"
    );
    expect(translate("zh", "settings.providerRecoveryFailed")).toBe("服务恢复失败。");
    expect(translate("zh", "settings.providerRecoveryFailedWithMessage")).toBe(
      "服务恢复失败：{message}"
    );
    expect(translate("zh", "settings.backupRestoreDetail")).toBe(
      "备份恢复检查会保留当前数据库，等备份清单与 SQLite 副本通过校验后再执行。"
    );
  });
});

describe("polished zh — components", () => {
  it("component keys", () => {
    expect(translate("zh", "component.sceneBoard")).toBe("场景看板");
    expect(translate("zh", "component.acceptancePipeline")).toBe("章节验收流水线");
    expect(translate("zh", "component.riskScoreAria")).toBe("{label}：{score} 分");
    expect(translate("zh", "component.fatalEvidence")).toBe("致命问题证据");
    expect(translate("zh", "component.noFatalAuditFinding")).toBe("无致命问题");
    expect(translate("zh", "component.noFatalEvidence")).toBe("当前没有可显示的致命证据。");
    expect(translate("zh", "component.waitingAuditEvidence")).toBe("等待后端返回审计证据...");
    expect(translate("zh", "component.loadProjectionBeforeRecommendations")).toBe(
      "请先加载演示数据，再查看审计建议。"
    );
  });
});
