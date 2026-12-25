import { useCallback, useEffect, useMemo, useState } from "react";
import { useSettings } from "../../../hooks/useSettings";
import {
  commands,
  type PostProcessApiFormat,
  type PostProcessProvider,
} from "@/bindings";
import { notify } from "@/stores/noticeStore";
import type { ModelOption } from "./types";
import type { DropdownOption } from "../../ui/Dropdown";

type PostProcessProviderState = {
  providerOptions: DropdownOption[];
  selectedProviderId: string;
  selectedProvider: PostProcessProvider | undefined;
  /** The built-in `custom` slot or any user-added `custom_*` instance. */
  isCustomProvider: boolean;
  /** A user-added `custom_*` instance — deletable, unlike the built-in slot. */
  isCustomProviderInstance: boolean;
  isAppleProvider: boolean;
  /** The user's MoaWee server: an address instead of a key. */
  isMoaWeeProvider: boolean;
  appleIntelligenceUnavailable: boolean;
  baseUrl: string;
  handleBaseUrlChange: (value: string) => void;
  isBaseUrlUpdating: boolean;
  apiFormat: PostProcessApiFormat;
  handleApiFormatChange: (value: PostProcessApiFormat) => void;
  isApiFormatUpdating: boolean;
  apiKey: string;
  handleApiKeyChange: (value: string) => void;
  isApiKeyUpdating: boolean;
  model: string;
  handleModelChange: (value: string) => void;
  modelOptions: ModelOption[];
  isModelUpdating: boolean;
  isFetchingModels: boolean;
  /** The selected provider's display name (custom providers are renamable). */
  providerLabel: string;
  handleLabelChange: (value: string) => void;
  isLabelUpdating: boolean;
  handleAddCustomProvider: () => void;
  isAddingProvider: boolean;
  handleDeleteCustomProvider: () => void;
  isDeletingProvider: boolean;
  handleProviderSelect: (providerId: string) => void;
  handleModelSelect: (value: string) => void;
  handleModelCreate: (value: string) => void;
  handleRefreshModels: () => void;
};

const APPLE_PROVIDER_ID = "apple_intelligence";
const MOAWEE_PROVIDER_ID = "moawee";

/** A user-editable endpoint: the built-in `custom` slot plus any user-added
 * `custom_*` instance. Mirrors `is_custom_provider_id` on the Rust side. */
const isCustomProviderId = (id: string | null | undefined): boolean =>
  !!id && (id === "custom" || id.startsWith("custom_"));

export const usePostProcessProviderState = (): PostProcessProviderState => {
  const {
    settings,
    isUpdating,
    setPostProcessProvider,
    refreshSettings,
    updatePostProcessBaseUrl,
    updatePostProcessApiFormat,
    updatePostProcessApiKey,
    updatePostProcessModel,
    fetchPostProcessModels,
    postProcessModelOptions,
  } = useSettings();

  // Settings are guaranteed to have providers after migration
  const providers = settings?.post_process_providers || [];

  const selectedProviderId = useMemo(() => {
    return settings?.post_process_provider_id || providers[0]?.id || "openai";
  }, [providers, settings?.post_process_provider_id]);

  const selectedProvider = useMemo(() => {
    return (
      providers.find((provider) => provider.id === selectedProviderId) ||
      providers[0]
    );
  }, [providers, selectedProviderId]);

  const isAppleProvider = selectedProvider?.id === APPLE_PROVIDER_ID;
  const isMoaWeeProvider = selectedProvider?.id === MOAWEE_PROVIDER_ID;
  const [appleIntelligenceUnavailable, setAppleIntelligenceUnavailable] =
    useState(false);

  const isCustomProvider = isCustomProviderId(selectedProvider?.id);
  const isCustomProviderInstance = !!selectedProvider?.id.startsWith("custom_");
  const providerLabel = selectedProvider?.label ?? "";

  // Saving flags for the custom-provider management actions; the shared
  // provider fields go through the store's isUpdating map, keyed per field.
  const [isLabelUpdating, setIsLabelUpdating] = useState(false);
  const [isAddingProvider, setIsAddingProvider] = useState(false);
  const [isDeletingProvider, setIsDeletingProvider] = useState(false);

  // Use settings directly as single source of truth
  const baseUrl = selectedProvider?.base_url ?? "";
  const apiFormat = selectedProvider?.api_format ?? "openai";
  const apiKey = settings?.post_process_api_keys?.[selectedProviderId] ?? "";
  const model = settings?.post_process_models?.[selectedProviderId] ?? "";

  const providerOptions = useMemo<DropdownOption[]>(() => {
    // The user's own server first, the rest in their saved order.
    const moaweeFirst = [
      ...providers.filter((p) => p.id === MOAWEE_PROVIDER_ID),
      ...providers.filter((p) => p.id !== MOAWEE_PROVIDER_ID),
    ];
    return moaweeFirst.map((provider) => ({
      value: provider.id,
      label: provider.label,
    }));
  }, [providers]);

  const handleProviderSelect = useCallback(
    async (providerId: string) => {
      // Clear error state on any selection attempt (allows dismissing the error)
      setAppleIntelligenceUnavailable(false);

      if (providerId === selectedProviderId) return;

      // Check Apple Intelligence availability before selecting
      if (providerId === APPLE_PROVIDER_ID) {
        const available = await commands.checkAppleIntelligenceAvailable();
        if (!available) {
          setAppleIntelligenceUnavailable(true);
          // Don't return - still set the provider so dropdown shows the selection
          // The backend gracefully handles unavailable Apple Intelligence
        }
      }

      await setPostProcessProvider(providerId);

      // Auto-fetch available models for the new provider so the model dropdown
      // reflects what's actually valid. Without this, a stale model value from a
      // previous provider/base_url can persist and silently 404 at runtime.
      // Skip when the provider isn't configured yet (no API key / empty base URL)
      // to avoid unnecessary backend errors.
      if (providerId !== APPLE_PROVIDER_ID) {
        const provider = providers.find((p) => p.id === providerId);
        const apiKey = settings?.post_process_api_keys?.[providerId] ?? "";
        const hasBaseUrl = (provider?.base_url ?? "").trim() !== "";
        const hasApiKey = apiKey.trim() !== "";

        // MoaWee needs no key: its address is always set.
        if (
          providerId === MOAWEE_PROVIDER_ID ||
          (isCustomProviderId(provider?.id) ? hasBaseUrl : hasApiKey)
        ) {
          void fetchPostProcessModels(providerId);
        }
      }
    },
    [
      selectedProviderId,
      setPostProcessProvider,
      fetchPostProcessModels,
      providers,
      settings,
    ],
  );

  const handleLabelChange = useCallback(
    async (value: string) => {
      if (!selectedProvider || !isCustomProvider) return;
      const trimmed = value.trim();
      if (!trimmed || trimmed === selectedProvider.label) return;
      setIsLabelUpdating(true);
      try {
        const result = await commands.setPostProcessProviderLabel(
          selectedProvider.id,
          trimmed,
        );
        if (result.status === "error") {
          notify({ title: result.error });
          return;
        }
        await refreshSettings();
      } catch (error) {
        console.error("Failed to rename the provider:", error);
        notify({ title: String(error) });
      } finally {
        setIsLabelUpdating(false);
      }
    },
    [selectedProvider, isCustomProvider, refreshSettings],
  );

  const handleAddCustomProvider = useCallback(async () => {
    setIsAddingProvider(true);
    try {
      const result = await commands.addPostProcessCustomProvider("");
      if (result.status === "error") {
        notify({ title: result.error });
        return;
      }
      // Select the fresh instance so the fields below are ready to fill in.
      await setPostProcessProvider(result.data.id);
    } catch (error) {
      console.error("Failed to add a custom provider:", error);
      notify({ title: String(error) });
    } finally {
      setIsAddingProvider(false);
    }
  }, [setPostProcessProvider]);

  const handleDeleteCustomProvider = useCallback(async () => {
    if (!selectedProvider || !isCustomProviderInstance) return;
    setIsDeletingProvider(true);
    try {
      const result = await commands.deletePostProcessCustomProvider(
        selectedProvider.id,
      );
      if (result.status === "error") {
        notify({ title: result.error });
        return;
      }
      // The backend moved the active provider off the deleted one; the refresh
      // re-reads everything, selection included.
      await refreshSettings();
    } catch (error) {
      console.error("Failed to delete the provider:", error);
      notify({ title: String(error) });
    } finally {
      setIsDeletingProvider(false);
    }
  }, [selectedProvider, isCustomProviderInstance, refreshSettings]);

  const handleBaseUrlChange = useCallback(
    (value: string) => {
      if (!selectedProvider || !isCustomProviderId(selectedProvider.id)) {
        return;
      }
      const trimmed = value.trim();
      if (trimmed && trimmed !== baseUrl) {
        void updatePostProcessBaseUrl(selectedProvider.id, trimmed);
      }
    },
    [selectedProvider, baseUrl, updatePostProcessBaseUrl],
  );

  const handleApiFormatChange = useCallback(
    (value: PostProcessApiFormat) => {
      if (value !== apiFormat) {
        void updatePostProcessApiFormat(selectedProviderId, value);
      }
    },
    [apiFormat, selectedProviderId, updatePostProcessApiFormat],
  );

  const handleApiKeyChange = useCallback(
    (value: string) => {
      const trimmed = value.trim();
      if (trimmed !== apiKey) {
        void updatePostProcessApiKey(selectedProviderId, trimmed);
      }
    },
    [apiKey, selectedProviderId, updatePostProcessApiKey],
  );

  const handleModelChange = useCallback(
    (value: string) => {
      const trimmed = value.trim();
      if (trimmed !== model) {
        void updatePostProcessModel(selectedProviderId, trimmed);
      }
    },
    [model, selectedProviderId, updatePostProcessModel],
  );

  const handleModelSelect = useCallback(
    (value: string) => {
      void updatePostProcessModel(selectedProviderId, value.trim());
    },
    [selectedProviderId, updatePostProcessModel],
  );

  const handleModelCreate = useCallback(
    (value: string) => {
      void updatePostProcessModel(selectedProviderId, value);
    },
    [selectedProviderId, updatePostProcessModel],
  );

  // MoaWee needs no key, so its models are listed as soon as it is shown, and
  // again when its address changes or dictation moves to or from it (the big
  // models are offered only while dictation stays on this computer).
  const moaweeAddress = settings?.remote_transcription_base_url;
  const moaweeTranscribes = settings?.remote_transcription_enabled;
  useEffect(() => {
    if (isMoaWeeProvider) void fetchPostProcessModels(MOAWEE_PROVIDER_ID);
  }, [
    isMoaWeeProvider,
    moaweeAddress,
    moaweeTranscribes,
    fetchPostProcessModels,
  ]);

  const handleRefreshModels = useCallback(() => {
    if (isAppleProvider) return;
    void fetchPostProcessModels(selectedProviderId);
  }, [fetchPostProcessModels, isAppleProvider, selectedProviderId]);

  const availableModelsRaw = postProcessModelOptions[selectedProviderId] || [];

  const modelOptions = useMemo<ModelOption[]>(() => {
    const seen = new Set<string>();
    const options: ModelOption[] = [];

    const upsert = (value: string | null | undefined) => {
      const trimmed = value?.trim();
      if (!trimmed || seen.has(trimmed)) return;
      seen.add(trimmed);
      options.push({ value: trimmed, label: trimmed });
    };

    // Add available models from API
    for (const candidate of availableModelsRaw) {
      upsert(candidate);
    }

    // Ensure current model is in the list
    upsert(model);

    return options;
  }, [availableModelsRaw, model]);

  const isBaseUrlUpdating = isUpdating(
    `post_process_base_url:${selectedProviderId}`,
  );
  const isApiFormatUpdating = isUpdating(
    `post_process_api_format:${selectedProviderId}`,
  );
  const isApiKeyUpdating = isUpdating(
    `post_process_api_key:${selectedProviderId}`,
  );
  const isModelUpdating = isUpdating(
    `post_process_model:${selectedProviderId}`,
  );
  const isFetchingModels = isUpdating(
    `post_process_models_fetch:${selectedProviderId}`,
  );

  // No automatic fetching - user must click refresh button

  return {
    providerOptions,
    selectedProviderId,
    selectedProvider,
    isCustomProvider,
    isCustomProviderInstance,
    isAppleProvider,
    isMoaWeeProvider,
    appleIntelligenceUnavailable,
    baseUrl,
    handleBaseUrlChange,
    isBaseUrlUpdating,
    apiFormat,
    handleApiFormatChange,
    isApiFormatUpdating,
    apiKey,
    handleApiKeyChange,
    isApiKeyUpdating,
    model,
    handleModelChange,
    modelOptions,
    isModelUpdating,
    isFetchingModels,
    providerLabel,
    handleLabelChange,
    isLabelUpdating,
    handleAddCustomProvider,
    isAddingProvider,
    handleDeleteCustomProvider,
    isDeletingProvider,
    handleProviderSelect,
    handleModelSelect,
    handleModelCreate,
    handleRefreshModels,
  };
};
