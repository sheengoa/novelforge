import { Component, Fragment, type ErrorInfo, type ReactNode } from "react";

import { useI18n } from "../i18n";

type PageErrorBoundaryProps = {
  children: ReactNode;
};

type PageErrorBoundaryState = {
  hasError: boolean;
  /**
   * 重试代数（BIZ-08）：点击"重试"时自增并作为 key 重挂子树，
   * 让崩溃的页面/面板从全新的组件状态恢复，而不是复用出错实例。
   */
  attempt: number;
};

type ErrorFallbackProps = {
  title: string;
  detail: string;
  retryLabel: string;
  panelLevel: boolean;
  onRetry: () => void;
};

function ErrorFallback({
  title,
  detail,
  retryLabel,
  panelLevel,
  onRetry,
}: ErrorFallbackProps) {
  const sizeClass = panelLevel ? "p-4 text-sm" : "p-5 text-sm sm:p-6";
  const titleClass = panelLevel ? "text-sm font-semibold" : "text-lg font-semibold";

  return (
    <section
      role="alert"
      className={`mx-auto w-full max-w-3xl rounded-lg border border-blocker/30 bg-blocker/10 leading-6 text-blocker ${sizeClass}`}
    >
      <h1 className={titleClass}>{title}</h1>
      <p className="mt-2">{detail}</p>
      <button
        type="button"
        data-testid="error-boundary-retry"
        onClick={onRetry}
        className="focus-ring mt-3 inline-flex h-9 items-center rounded-md border border-blocker/40 px-3 text-xs font-semibold text-blocker hover:bg-blocker/10"
      >
        {retryLabel}
      </button>
    </section>
  );
}

/** 页面级降级文案（i18n），在边界组件内渲染以获得当前语言。 */
function PageFallback({ onRetry }: { onRetry: () => void }) {
  const { t } = useI18n();
  return (
    <ErrorFallback
      title={t("page.unavailableTitle")}
      detail={t("page.unavailableDetail")}
      retryLabel={t("common.retry")}
      panelLevel={false}
      onRetry={onRetry}
    />
  );
}

/** 面板级降级文案（BIZ-08）：只降级单个面板，不拖垮整页。 */
function PanelFallback({ onRetry }: { onRetry: () => void }) {
  const { t } = useI18n();
  return (
    <ErrorFallback
      title={t("panel.unavailableTitle")}
      detail={t("panel.unavailableDetail")}
      retryLabel={t("panel.retry")}
      panelLevel
      onRetry={onRetry}
    />
  );
}

type BoundaryVariant = "page" | "panel";

class ErrorBoundary extends Component<
  PageErrorBoundaryProps & { variant: BoundaryVariant },
  PageErrorBoundaryState
> {
  state: PageErrorBoundaryState = {
    hasError: false,
    attempt: 0,
  };

  static getDerivedStateFromError(): Partial<PageErrorBoundaryState> {
    return { hasError: true };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    if (this.props.variant === "panel") {
      console.error("NovelForge panel crashed", error, info);
      return;
    }
    console.error("NovelForge page crashed", error, info);
  }

  retry = () => {
    // 重置内部 key 重挂子树：错误状态清零，子组件按全新实例重建。
    this.setState((state) => ({ hasError: false, attempt: state.attempt + 1 }));
  };

  render() {
    if (this.state.hasError) {
      if (this.props.variant === "panel") {
        return <PanelFallback onRetry={this.retry} />;
      }
      return <PageFallback onRetry={this.retry} />;
    }

    // attempt 作为 key：重试后子树整体重挂，避免复用崩溃过的实例状态。
    return <Fragment key={this.state.attempt}>{this.props.children}</Fragment>;
  }
}

export function PageErrorBoundary(props: PageErrorBoundaryProps) {
  return <ErrorBoundary {...props} variant="page" />;
}

/** 面板级错误边界（BIZ-08）：包裹 Agent 群聊、正文面板等局部区域，
 * 崩溃只降级该面板（显示"该面板暂时不可用"+ 重试），不影响整页。 */
export function PanelErrorBoundary(props: PageErrorBoundaryProps) {
  return <ErrorBoundary {...props} variant="panel" />;
}
