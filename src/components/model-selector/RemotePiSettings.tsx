import React from "react";
import { useTranslation } from "react-i18next";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import { Input } from "../ui/Input";
import { Dropdown } from "../ui/Dropdown";
import { useSettings } from "../../hooks/useSettings";
import { PLAMO_TARGET_LANGUAGES } from "@/lib/plamoLanguages";

/** The Orange Pi override of the local transcription engine: a switch plus
 * the server URL, shown where the model is chosen. */
export const RemotePiSettings: React.FC = React.memo(() => {
  const { t } = useTranslation();
  const { getSetting, updateSetting, isUpdating } = useSettings();

  const enabled = getSetting("remote_transcription_enabled") || false;
  const baseUrl = getSetting("remote_transcription_base_url") || "";
  const targetLanguage = getSetting("plamo_target_language") || "en";

  return (
    <div className="space-y-2">
      <ToggleSwitch
        checked={enabled}
        onChange={(on) => updateSetting("remote_transcription_enabled", on)}
        isUpdating={isUpdating("remote_transcription_enabled")}
        label={t("settings.model.remotePi.title")}
        description={t("settings.model.remotePi.description")}
        descriptionMode="tooltip"
      />
      {enabled && (
        <Input
          variant="compact"
          defaultValue={baseUrl}
          placeholder="http://192.168.1.40:8884"
          onBlur={(e) => {
            const trimmed = e.target.value.trim();
            if (trimmed && trimmed !== baseUrl) {
              updateSetting("remote_transcription_base_url", trimmed);
            }
          }}
          disabled={isUpdating("remote_transcription_base_url")}
          className="w-full max-w-[380px]"
        />
      )}
      {enabled && (
        <Dropdown
          options={PLAMO_TARGET_LANGUAGES}
          selectedValue={targetLanguage}
          onSelect={(value) => updateSetting("plamo_target_language", value)}
          disabled={isUpdating("plamo_target_language")}
          className="w-full max-w-[380px]"
        />
      )}
    </div>
  );
});
RemotePiSettings.displayName = "RemotePiSettings";