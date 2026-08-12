import { createSignal, onMount, onCleanup, splitProps } from 'solid-js';
import { SelectField } from './ui/SelectField';
import { Button } from '@kobalte/core/button';
import { Separator } from '@kobalte/core/separator';
import { CloseIcon } from './icons';
import { getConfig, saveConfig } from '../commands';
import { applyTheme, getThemeNames, capitalize } from '../utils';
import { showError } from '../notify';
import './SettingsModal.css';

interface SettingsModalProps {
  onClose: () => void;
}

interface Config {
  favorites: string[];
  defaultDirectory: string | null;
  maxHistory: number | null;
  boardAnimationDuration: number | null;
  fontSize: number | null;
  columns: { key: string; visible: boolean; width: number }[] | null;
  theme: string | null;
  themes: Record<string, Record<string, string>> | null;
}

export function SettingsModal(props: SettingsModalProps) {
  onMount(() => {
    const keyHandler = (e: KeyboardEvent) => {
      if (e.key === 'Escape') props.onClose();
    };
    window.addEventListener('keydown', keyHandler);
    onCleanup(() => window.removeEventListener('keydown', keyHandler));
  });

  const [activeTab, setActiveTab] = createSignal<'appearance' | 'general' | 'advanced'>('appearance');
  const [config, setConfig] = createSignal<Config | null>(null);
  const [originalTheme, setOriginalTheme] = createSignal<string | null>(null);
  const [originalFontSize, setOriginalFontSize] = createSignal<number | null>(null);
  const [loading, setLoading] = createSignal(true);

  onMount(async () => {
    try {
      const cfg = await getConfig();
      setConfig(cfg);
      setOriginalTheme(cfg.theme ?? null);
      setOriginalFontSize(cfg.fontSize ?? null);
    } catch {
      setConfig(null);
    } finally {
      setLoading(false);
    }
  });

  const handleThemeChange = async (themeName: string | null) => {
    if (!config()) return;

    const newConfig = { ...config()!, theme: themeName };
    setConfig(newConfig);

    if (themeName && newConfig.themes) {
      applyTheme(themeName, newConfig.themes);
    }

    try {
      await saveConfig(newConfig);
    } catch (err) {
      showError('Failed to save theme', err instanceof Error ? err.message : String(err));
      if (originalTheme() && config().themes) {
        applyTheme(originalTheme(), config().themes);
      }
      setConfig(config());
    }
  };

  const handleFontSizeChange = async (fontSize: number) => {
    if (!config()) return;

    const newConfig = { ...config()!, fontSize };
    setConfig(newConfig);

    document.documentElement.style.setProperty('--font-size-base', `${fontSize}rem`);

    try {
      await saveConfig(newConfig);
    } catch (err) {
      showError('Failed to save font size', err instanceof Error ? err.message : String(err));
      if (originalFontSize() != null) {
        document.documentElement.style.setProperty('--font-size-base', `${originalFontSize()}rem`);
      }
      setConfig(config());
    }
  };

  const handleResetTheme = async () => {
    await handleThemeChange(originalTheme());
  };

  const handleResetFontSize = async () => {
    await handleFontSizeChange(originalFontSize() ?? 0.9);
  };

  const themeOptions = config()?.themes ? getThemeNames(config().themes) : [];
  const currentTheme = config()?.theme ?? null;
  const currentFontSize = config()?.fontSize ?? null;

  if (loading) {
    return (
      <div class="settings-modal__overlay">
        <div class="settings-modal">
          <div class="settings-modal__header">
            <h2 class="settings-modal__title">Settings</h2>
          </div>
          <div class="settings-modal__body">
            <div class="settings-modal__loading">Loading...</div>
          </div>
        </div>
      </div>
    );
  }

  return (
    <div class="settings-modal__overlay" onClick={props.onClose}>
      <div class="settings-modal" onClick={(e) => e.stopPropagation()}>
        <div class="settings-modal__header">
          <h2 class="settings-modal__title">Settings</h2>
          <button class="settings-modal__close" type="button" onClick={props.onClose} title="Close">
            <CloseIcon size={14} />
          </button>
        </div>

        <div class="settings-modal__body">
          <div class="settings-modal__tabs" role="tablist">
            <button
              class={`settings-modal__tab ${activeTab() === 'appearance' ? 'active' : ''}`}
              role="tab"
              onClick={() => setActiveTab('appearance')}
            >
              Appearance
            </button>
            <button
              class={`settings-modal__tab ${activeTab() === 'general' ? 'active' : ''}`}
              role="tab"
              onClick={() => setActiveTab('general')}
            >
              General
            </button>
            <button
              class={`settings-modal__tab ${activeTab() === 'advanced' ? 'active' : ''}`}
              role="tab"
              onClick={() => setActiveTab('advanced')}
            >
              Advanced
            </button>
          </div>

          <Separator class="settings-modal__tab-separator" />

          <div class="settings-modal__panel" role="tabpanel">
            {activeTab() === 'appearance' && (
              <AppearanceTab
                themeOptions={themeOptions}
                currentTheme={currentTheme}
                currentFontSize={currentFontSize}
                onThemeChange={handleThemeChange}
                onFontSizeChange={handleFontSizeChange}
                onResetTheme={handleResetTheme}
                onResetFontSize={handleResetFontSize}
                canResetTheme={originalTheme() !== currentTheme}
                canResetFontSize={originalFontSize() !== currentFontSize}
              />
            )}
            {activeTab() === 'general' && <GeneralTab />}
            {activeTab() === 'advanced' && <AdvancedTab />}
          </div>
        </div>
      </div>
    </div>
  );
}

function AppearanceTab(props: {
  themeOptions: string[];
  currentTheme: string | null;
  currentFontSize: number | null;
  onThemeChange: (theme: string | null) => void;
  onFontSizeChange: (size: number) => void;
  onResetTheme: () => void;
  onResetFontSize: () => void;
  canResetTheme: boolean;
  canResetFontSize: boolean;
}) {
  const fontSizeOptions = [0.75, 0.8, 0.85, 0.9, 1.0, 1.1, 1.2];

  return (
    <div>
      <div class="settings-modal__section">
        <h3 class="settings-modal__section-title">Theme</h3>
        <p class="settings-modal__section-description">
          Select a color theme. Changes apply immediately.
        </p>

        <div class="settings-modal__field">
          <label class="settings-modal__label" for="theme-select">Theme</label>
          <div class="settings-modal__field-row">
            <SelectField
              id="theme-select"
              options={props.themeOptions}
              optionValue={(opt: string) => opt}
              optionLabel={(opt: string) => capitalize(opt)}
              placeholder="Select theme"
              value={props.currentTheme}
              onChange={props.onThemeChange}
              ariaLabel="Select theme"
            />
            {props.canResetTheme && (
              <Button
                class="settings-modal__reset-button"
                variant="ghost"
                size="sm"
                onClick={props.onResetTheme}
              >
                Reset
              </Button>
            )}
          </div>
        </div>
      </div>

      <div class="settings-modal__section">
        <h3 class="settings-modal__section-title">Font Size</h3>
        <p class="settings-modal__section-description">
          Base font size for the application. This overrides any theme font size.
        </p>
        <div class="settings-modal__field">
          <label class="settings-modal__label" for="font-size-select">Font Size</label>
          <div class="settings-modal__field-row">
            <SelectField
              id="font-size-select"
              options={fontSizeOptions}
              optionValue={(opt: number) => opt}
              optionLabel={(opt: number) => `${Math.round(opt * 100)}%`}
              placeholder="Select font size"
              value={props.currentFontSize}
              onChange={props.onFontSizeChange}
              ariaLabel="Select font size"
            />
            {props.canResetFontSize && (
              <Button
                class="settings-modal__reset-button"
                variant="ghost"
                size="sm"
                onClick={props.onResetFontSize}
              >
                Reset
              </Button>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}

function GeneralTab() {
  return (
    <div class="settings-modal__section">
      <h3 class="settings-modal__section-title">General</h3>
      <p class="settings-modal__placeholder">General settings coming soon.</p>
    </div>
  );
}

function AdvancedTab() {
  return (
    <div class="settings-modal__section">
      <h3 class="settings-modal__section-title">Advanced</h3>
      <p class="settings-modal__placeholder">Advanced settings coming soon.</p>
    </div>
  );
}