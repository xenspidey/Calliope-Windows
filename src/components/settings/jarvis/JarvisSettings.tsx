// Calliope: settings for Jarvis mode (talk to the Hermes agent).
// Uses plain `invoke` rather than the generated bindings, so the fork's
// commands stay out of upstream's bindings.ts.
import React, { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { invoke } from "@tauri-apps/api/core";
import { RefreshCw } from "lucide-react";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { SettingContainer } from "../../ui/SettingContainer";
import { Input } from "../../ui/Input";
import { Button } from "../../ui/Button";
import { Select } from "../../ui/Select";
import { ShortcutInput } from "../ShortcutInput";

type ReplyMode = "auto" | "voice" | "text";

interface JarvisConfig {
  url: string;
  api_key_file: string;
  model: string;
  title: string;
  reply_mode: ReplyMode;
  exit_phrases: string;
  memory_minutes: number;
  voice: string;
  rate: number;
  panel_seconds: number;
  key_source: "inline" | "file" | "none";
  voices: string[];
  output_device: string;
  output_is_bluetooth: boolean;
  windows: boolean;
}

type Update = Partial<
  Omit<
    JarvisConfig,
    | "key_source"
    | "voices"
    | "output_device"
    | "output_is_bluetooth"
    | "windows"
  > & { api_key: string }
>;

/** Text field that saves on blur or Enter. */
const LazyInput: React.FC<{
  value: string;
  onSave: (v: string) => void;
  type?: string;
  placeholder?: string;
}> = ({ value, onSave, type = "text", placeholder }) => {
  const [draft, setDraft] = useState(value);
  useEffect(() => setDraft(value), [value]);
  return (
    <Input
      type={type}
      value={draft}
      placeholder={placeholder}
      className="w-72"
      onChange={(e) => setDraft(e.target.value)}
      onBlur={() => draft !== value && onSave(draft)}
      onKeyDown={(e) => {
        if (e.key === "Enter") (e.target as HTMLInputElement).blur();
      }}
    />
  );
};

export const JarvisSettings: React.FC = () => {
  const { t } = useTranslation();
  const [cfg, setCfg] = useState<JarvisConfig | null>(null);
  const [keyDraft, setKeyDraft] = useState("");
  const [testResult, setTestResult] = useState<{
    ok: boolean;
    text: string;
  } | null>(null);
  const [testing, setTesting] = useState(false);

  const reload = useCallback(async () => {
    setCfg(await invoke<JarvisConfig>("jarvis_get_config"));
  }, []);

  useEffect(() => {
    reload();
  }, [reload]);

  const save = async (update: Update) => {
    await invoke("jarvis_set_config", { update });
    await reload();
  };

  const runTest = async () => {
    setTesting(true);
    setTestResult(null);
    try {
      const text = await invoke<string>("jarvis_test");
      setTestResult({ ok: true, text });
    } catch (e) {
      setTestResult({ ok: false, text: String(e) });
    } finally {
      setTesting(false);
    }
  };

  if (!cfg) return null;

  const modeOptions = (["auto", "voice", "text"] as ReplyMode[]).map((m) => ({
    value: m,
    label: t(`jarvis.replyMode.${m}`),
  }));
  const voiceOptions = [
    { value: "", label: t("jarvis.voice.default") },
    ...cfg.voices.map((v) => ({ value: v, label: v })),
  ];

  return (
    <div className="max-w-3xl w-full mx-auto space-y-6">
      <SettingsGroup title={t("jarvis.groups.hotkey")}>
        <ShortcutInput
          shortcutId="jarvis"
          descriptionMode="tooltip"
          grouped={true}
        />
      </SettingsGroup>

      <SettingsGroup title={t("jarvis.groups.server")}>
        <SettingContainer
          title={t("jarvis.url.title")}
          description={t("jarvis.url.description")}
          descriptionMode="tooltip"
          grouped
        >
          <LazyInput value={cfg.url} onSave={(url) => save({ url })} />
        </SettingContainer>
        <SettingContainer
          title={t("jarvis.apiKey.title")}
          description={`${t("jarvis.apiKey.description")} ${t(`jarvis.keySource.${cfg.key_source}`)}`}
          descriptionMode="inline"
          grouped
        >
          <div className="flex gap-2 items-center">
            <Input
              type="password"
              value={keyDraft}
              className="w-56"
              placeholder={
                cfg.key_source === "inline"
                  ? t("jarvis.apiKey.placeholderSet")
                  : t("jarvis.apiKey.placeholderEmpty")
              }
              onChange={(e) => setKeyDraft(e.target.value)}
              onBlur={() => {
                if (keyDraft.trim()) {
                  save({ api_key: keyDraft.trim() });
                  setKeyDraft("");
                }
              }}
              onKeyDown={(e) => {
                if (e.key === "Enter") (e.target as HTMLInputElement).blur();
              }}
            />
            {cfg.key_source === "inline" && (
              <Button
                variant="secondary"
                size="sm"
                onClick={() => save({ api_key: "" })}
              >
                {t("jarvis.apiKey.clear")}
              </Button>
            )}
          </div>
        </SettingContainer>
        <SettingContainer
          title={t("jarvis.keyFile.title")}
          description={t("jarvis.keyFile.description")}
          descriptionMode="tooltip"
          grouped
        >
          <LazyInput
            value={cfg.api_key_file}
            onSave={(api_key_file) => save({ api_key_file })}
          />
        </SettingContainer>
        <SettingContainer
          title={t("jarvis.model.title")}
          description={t("jarvis.model.description")}
          descriptionMode="tooltip"
          grouped
        >
          <LazyInput value={cfg.model} onSave={(model) => save({ model })} />
        </SettingContainer>
        <SettingContainer
          title={t("jarvis.test.button")}
          description={testResult?.text ?? ""}
          descriptionMode="inline"
          grouped
        >
          <Button
            variant="secondary"
            size="sm"
            disabled={testing}
            onClick={runTest}
          >
            {testing ? t("jarvis.test.testing") : t("jarvis.test.button")}
          </Button>
        </SettingContainer>
      </SettingsGroup>

      <SettingsGroup title={t("jarvis.groups.replies")}>
        <SettingContainer
          title={t("jarvis.replyMode.title")}
          description={
            cfg.windows
              ? t("jarvis.replyMode.description")
              : t("jarvis.notWindows")
          }
          descriptionMode="tooltip"
          grouped
        >
          <Select
            value={cfg.reply_mode}
            options={modeOptions}
            className="w-72"
            onChange={(v) => v && save({ reply_mode: v as ReplyMode })}
          />
        </SettingContainer>
        {cfg.windows && (
          <SettingContainer
            title={t("jarvis.output.title")}
            description={
              cfg.output_is_bluetooth
                ? t("jarvis.output.bluetooth")
                : t("jarvis.output.other")
            }
            descriptionMode="inline"
            grouped
          >
            <div className="flex gap-2 items-center text-sm">
              <span>{cfg.output_device}</span>
              <Button variant="secondary" size="sm" onClick={reload}>
                <RefreshCw size={14} />
              </Button>
            </div>
          </SettingContainer>
        )}
        <SettingContainer
          title={t("jarvis.voice.title")}
          description={t("jarvis.voice.description")}
          descriptionMode="tooltip"
          grouped
        >
          <div className="flex gap-2 items-center">
            <Select
              value={cfg.voice}
              options={voiceOptions}
              className="w-56"
              onChange={(v) => save({ voice: v ?? "" })}
            />
            <Button
              variant="secondary"
              size="sm"
              onClick={() => invoke("jarvis_speak_test")}
            >
              {t("jarvis.voice.test")}
            </Button>
          </div>
        </SettingContainer>
        <SettingContainer
          title={t("jarvis.rate.title")}
          description={t("jarvis.rate.description")}
          descriptionMode="tooltip"
          grouped
        >
          <LazyInput
            type="number"
            value={String(cfg.rate)}
            onSave={(v) => save({ rate: Number(v) || 1 })}
          />
        </SettingContainer>
        <SettingContainer
          title={t("jarvis.panel.title")}
          description={t("jarvis.panel.description")}
          descriptionMode="tooltip"
          grouped
        >
          <LazyInput
            type="number"
            value={String(cfg.panel_seconds)}
            onSave={(v) => save({ panel_seconds: Math.max(0, Number(v) || 0) })}
          />
        </SettingContainer>
      </SettingsGroup>

      <SettingsGroup title={t("jarvis.groups.conversation")}>
        <SettingContainer
          title={t("jarvis.title.title")}
          description={t("jarvis.title.description")}
          descriptionMode="tooltip"
          grouped
        >
          <LazyInput value={cfg.title} onSave={(title) => save({ title })} />
        </SettingContainer>
        <SettingContainer
          title={t("jarvis.memory.title")}
          description={t("jarvis.memory.description")}
          descriptionMode="tooltip"
          grouped
        >
          <LazyInput
            type="number"
            value={String(cfg.memory_minutes)}
            onSave={(v) =>
              save({ memory_minutes: Math.max(0, Number(v) || 0) })
            }
          />
        </SettingContainer>
        <SettingContainer
          title={t("jarvis.exit.title")}
          description={t("jarvis.exit.description")}
          descriptionMode="tooltip"
          grouped
        >
          <LazyInput
            value={cfg.exit_phrases}
            onSave={(exit_phrases) => save({ exit_phrases })}
          />
        </SettingContainer>
        <SettingContainer
          title={t("jarvis.newConversation")}
          description=""
          descriptionMode="tooltip"
          grouped
        >
          <Button
            variant="secondary"
            size="sm"
            onClick={() => invoke("jarvis_new_conversation")}
          >
            {t("jarvis.newConversation")}
          </Button>
        </SettingContainer>
      </SettingsGroup>
    </div>
  );
};
