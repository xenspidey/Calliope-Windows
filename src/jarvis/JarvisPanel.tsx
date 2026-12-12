import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { X } from "lucide-react";

interface Turn {
  role: "you" | "jarvis" | "error";
  text: string;
}

interface PanelState {
  status: "idle" | "thinking" | "speaking";
  spoken: boolean;
  turns: Turn[];
}

const JarvisPanel: React.FC = () => {
  const { t } = useTranslation();
  const [state, setState] = useState<PanelState>({
    status: "idle",
    spoken: false,
    turns: [],
  });
  const bottom = useRef<HTMLDivElement>(null);

  useEffect(() => {
    invoke<PanelState>("jarvis_get_state").then(setState);
    const un = listen<PanelState>("jarvis-update", (e) => setState(e.payload));
    return () => {
      un.then((f) => f());
    };
  }, []);

  useEffect(() => {
    bottom.current?.scrollIntoView({ block: "end" });
  }, [state]);

  return (
    <div className="h-full w-full p-2">
      <div className="h-full flex flex-col rounded-xl border border-line-strong bg-background/95 text-text shadow-lg overflow-hidden">
        <div className="flex items-center justify-between px-3 py-2 border-b border-line">
          <div className="flex items-center gap-2 text-sm font-semibold">
            <span
              className={`inline-block w-2 h-2 rounded-full ${
                state.status === "idle"
                  ? "bg-text/40"
                  : "bg-logo-primary animate-pulse"
              }`}
            />
            {t("jarvis.panelUi.jarvis")}
            {state.status === "thinking" && (
              <span className="font-normal opacity-70">
                {t("jarvis.panelUi.thinking")}
              </span>
            )}
            {state.status === "speaking" && (
              <span className="font-normal opacity-70">
                {t("jarvis.panelUi.speaking")}
              </span>
            )}
          </div>
          <div className="flex gap-1">
            {state.status === "speaking" && (
              <button
                className="text-xs px-2 py-1 rounded hover:bg-line"
                onClick={() => invoke("jarvis_stop_speaking")}
              >
                {t("jarvis.panelUi.stop")}
              </button>
            )}
            <button
              className="text-xs px-2 py-1 rounded hover:bg-line"
              aria-label={t("jarvis.panelUi.close")}
              onClick={() => invoke("jarvis_hide_panel")}
            >
              <X size={14} />
            </button>
          </div>
        </div>
        <div className="flex-1 overflow-y-auto px-3 py-2 space-y-2 text-sm select-text">
          {state.turns.length === 0 && (
            <div className="opacity-60">{t("jarvis.panelUi.empty")}</div>
          )}
          {state.turns.map((turn, i) => (
            <div
              key={i}
              className={
                turn.role === "you"
                  ? "opacity-70"
                  : turn.role === "error"
                    ? "text-red-500"
                    : ""
              }
            >
              {turn.role !== "error" && (
                <span className="font-semibold me-1">
                  {turn.role === "you"
                    ? t("jarvis.panelUi.you")
                    : t("jarvis.panelUi.jarvis")}
                  :
                </span>
              )}
              <span className="whitespace-pre-wrap">{turn.text}</span>
            </div>
          ))}
          <div ref={bottom} />
        </div>
      </div>
    </div>
  );
};

export default JarvisPanel;
