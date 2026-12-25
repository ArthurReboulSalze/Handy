import React, { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { catalog } from "@handy-computer/models";
import { Dropdown } from "@/components/ui/Dropdown";
import { InfoTooltip } from "@/components/ui/InfoTooltip";
import { Radio } from "@/components/ui/Radio";
import { Switch } from "@/components/ui/Switch";
import { ModelTableRow } from "@/components/shared/modelTable/ModelTableRow";
import { MoaWeeAddressField } from "@/components/moawee/MoaWeeAddressField";
import { useSettings } from "@/hooks/useSettings";
import { useModelsLocked } from "@/stores/transcriptionJobsStore";
import {
  MOAWEE_DEFAULT_LANGUAGE,
  MOAWEE_LANGUAGES,
  MOAWEE_NAME,
  MOAWEE_TRANSCRIPTION_MODELS,
} from "@/lib/moawee";
import { languageName } from "@/lib/constants/languages";
import type { Entry } from "./modelEntries";

/** The row's id in the table; no model on this computer has it. */
export const MOAWEE_ROW_ID = "moawee";

/** The server transcribes with Cohere Transcribe 2 Nano: it grades the row. */
const SERVER_MODEL = catalog.models.find(
  (m) => m.id === "cohere-transcribe-2.0-nano",
);

/** MoaWee as the table shows it, so the search finds it like any model. */
export const useMoaWeeEntry = (): Entry => {
  const { t } = useTranslation();
  return useMemo(
    () => ({
      id: MOAWEE_ROW_ID,
      name: MOAWEE_NAME,
      description: t("settings.moawee.description"),
      languages: MOAWEE_LANGUAGES,
      streaming: true,
      translate: false,
      sizeMb: 0,
      quant: null,
      kind: "curated",
      model: SERVER_MODEL,
    }),
    [t],
  );
};

/** A short label with its explanation, ahead of a control on the same line. */
const Label: React.FC<{ text: string; help: string }> = ({ text, help }) => (
  <span className="flex shrink-0 items-center gap-1.5">
    <span className="text-sm font-medium">{text}</span>
    <InfoTooltip text={help} />
  </span>
);

/** One switch with its label, two of them sharing a line. */
const InlineSwitch: React.FC<{
  label: string;
  help: string;
  checked: boolean;
  busy: boolean;
  onChange: (on: boolean) => void;
}> = ({ label, help, checked, busy, onChange }) => (
  <span className="flex items-center gap-3">
    <Label text={label} help={help} />
    <Switch
      checked={checked}
      onChange={onChange}
      disabled={busy}
      ariaLabel={label}
    />
  </span>
);

/** MoaWee's options: they open inside its row once it's the model in use. */
const MoaWeeOptions: React.FC = () => {
  const { t, i18n } = useTranslation();
  const { getSetting, updateSetting, isUpdating } = useSettings();
  // Shared with the models on this computer. One the server can't hear (or
  // "auto") is shown as the server's own default.
  const chosen = getSetting("selected_language") || "auto";
  const language = MOAWEE_LANGUAGES.includes(chosen)
    ? chosen
    : MOAWEE_DEFAULT_LANGUAGE;
  const languageOptions = MOAWEE_LANGUAGES.map((code) => ({
    value: code,
    label: languageName(code, i18n.language),
  }));
  const streaming = getSetting("remote_streaming_enabled") || false;
  const clean = getSetting("clean_transcript") || false;

  return (
    // Lined up with the name; clicks here never pick the row again.
    <div className="flex flex-col gap-[8px] ps-[42px] pe-[14px] pb-[12px] pt-[2px]">
      {/* Address and model share one line; the address takes what the
          model menu leaves. */}
      <div className="flex items-center gap-4">
        <label className="flex min-w-0 flex-1 items-center gap-2">
          <span className="shrink-0 text-sm font-medium">
            {t("settings.moawee.server")}
          </span>
          <MoaWeeAddressField className="min-w-[120px] flex-1" />
        </label>
        <span className="flex shrink-0 items-center gap-2">
          <span className="text-sm font-medium">
            {t("settings.postProcessing.api.model.title")}
          </span>
          <Dropdown
            options={MOAWEE_TRANSCRIPTION_MODELS}
            selectedValue={MOAWEE_TRANSCRIPTION_MODELS[0].value}
            onSelect={() => {}}
            className="w-[200px]"
          />
        </span>
      </div>
      <div className="flex flex-wrap items-center gap-x-5 gap-y-2">
        <InlineSwitch
          label={t("settings.modelSettings.cleanTranscript.label")}
          help={t("settings.modelSettings.cleanTranscript.description")}
          checked={clean}
          busy={isUpdating("clean_transcript")}
          onChange={(on) => updateSetting("clean_transcript", on)}
        />
        <InlineSwitch
          label={t("settings.moawee.streaming.title")}
          help={t("settings.moawee.streaming.description")}
          checked={streaming}
          busy={isUpdating("remote_streaming_enabled")}
          onChange={(on) => updateSetting("remote_streaming_enabled", on)}
        />
        {/* The language, on the right of the same line. */}
        <span className="ms-auto flex items-center gap-2">
          <span className="text-sm font-medium">
            {t("settings.general.language.title")}
          </span>
          <Dropdown
            options={languageOptions}
            selectedValue={language}
            onSelect={(code) => updateSetting("selected_language", code)}
            disabled={isUpdating("selected_language")}
            className="w-[130px] [&>button]:min-w-0"
          />
        </span>
      </div>
    </div>
  );
};

/** MoaWee among the models: picking it sends dictation to the server and
 * opens its options inside the same cell. Picking a model on this computer
 * takes dictation back. */
export const MoaWeeRow: React.FC<{ entry: Entry }> = ({ entry }) => {
  const { t } = useTranslation();
  const { getSetting, updateSetting, isUpdating } = useSettings();
  const locked = useModelsLocked();
  const active = getSetting("remote_transcription_enabled") || false;
  const busy = isUpdating("remote_transcription_enabled");
  // Pressed while a file transcribes: the row says why nothing happened.
  const [told, setTold] = useState(false);
  const inert = locked && !active;

  useEffect(() => {
    if (!locked) setTold(false);
  }, [locked]);

  const act = () => {
    if (active || busy) return;
    if (inert) {
      setTold(true);
      return;
    }
    void updateSetting("remote_transcription_enabled", true);
  };

  return (
    <div
      className={`flex flex-none flex-col rounded-control ${active ? "bg-line" : ""}`}
    >
      <ModelTableRow
        entry={entry}
        selected={active}
        mark={<Radio checked={active} />}
        line={
          (locked && active) || (told && inert)
            ? t("modelSelector.lockedWhileTranscribing")
            : undefined
        }
        slot={<span />}
        tag={t("settings.moawee.server")}
        inert={inert}
        onDisk
        onActivate={act}
      />
      {active && <MoaWeeOptions />}
    </div>
  );
};
