import { createSignal, createMemo, onMount, onCleanup, Show } from 'solid-js';
import { SelectField } from './ui/SelectField';
import { Button } from '@kobalte/core/button';
import { CloseIcon, PaletteIcon, SlidersIcon, WrenchIcon } from './icons';
import { getConfig, saveConfig } from '../commands';
import { applyTheme, applyDefaultTheme, getThemeNames, capitalize } from '../utils';
import { isIconSize, setToolbarIconSize } from '../uiPreferences';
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
  iconSize: string | null;
  columns: { key: string; visible: boolean; width: number }[] | null;
  theme: string | null;
  themes: Record<string, Record<string, string>> | null;
}

const DEFAULT_FONT_SIZE = 0.9;
const DEFAULT_ICON_SIZE = 'medium';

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
  const [originalIconSize, setOriginalIconSize] = createSignal<string | null>(null);
  const [loading, setLoading] = createSignal(true);

  onMount(async () => {
    try {
      const cfg = await getConfig();
      setConfig(cfg);
      setOriginalTheme(cfg.theme ?? 'default');
      setOriginalFontSize(cfg.fontSize ?? DEFAULT_FONT_SIZE);
      setOriginalIconSize(isIconSize(cfg.iconSize) ? cfg.iconSize : DEFAULT_ICON_SIZE);
    } catch {
      setConfig(null);
    } finally {
      setLoading(false);
    }
  });

  const handleThemeChange = async (themeName: string | null) => {
    if (!config()) return;

    const normalized = themeName === null || themeName === 'default' ? null : themeName;
    const newConfig = { ...config()!, theme: normalized };
    setConfig(newConfig);

    if (normalized && newConfig.themes) {
      applyTheme(normalized, newConfig.themes);
    } else {
      applyDefaultTheme();
    }

    try {
      await saveConfig(newConfig);
    } catch (err) {
      showError('Failed to save theme', err instanceof Error ? err.message : String(err));
      const theme = originalTheme();
      if (theme && theme !== 'default' && config()?.themes) {
        applyTheme(theme, config()!.themes);
      } else {
        applyDefaultTheme();
      }
      setConfig(config());
    }
  };

  const handleFontSizeChange = async (fontSize: number | null) => {
    if (!config() || fontSize == null) return;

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

  const handleIconSizeChange = async (iconSize: string | null) => {
    if (!config() || !isIconSize(iconSize)) return;

    const newConfig = { ...config()!, iconSize };
    setConfig(newConfig);
    setToolbarIconSize(iconSize);

    try {
      await saveConfig(newConfig);
    } catch (err) {
      showError('Failed to save icon size', err instanceof Error ? err.message : String(err));
      const originalSize = originalIconSize();
      const original = isIconSize(originalSize) ? originalSize : DEFAULT_ICON_SIZE;
      setToolbarIconSize(original);
      setConfig(config());
    }
  };

  const handleResetTheme = async () => {
    await handleThemeChange(originalTheme());
  };

  const handleResetFontSize = async () => {
    await handleFontSizeChange(originalFontSize() ?? DEFAULT_FONT_SIZE);
  };

  const handleResetIconSize = async () => {
    await handleIconSizeChange(originalIconSize() ?? DEFAULT_ICON_SIZE);
  };

  const themes = createMemo(() => config()?.themes ?? null);
  const themeOptions = createMemo(() => {
    const t = themes();
    const custom = t ? getThemeNames(t).filter((name) => name !== 'default') : [];
    return ['default', ...custom];
  });
  const currentTheme = createMemo(() => config()?.theme ?? 'default');
  const currentFontSize = createMemo(() => config()?.fontSize ?? DEFAULT_FONT_SIZE);
  const currentIconSize = createMemo(() => {
    const s = config()?.iconSize;
    return isIconSize(s) ? s : DEFAULT_ICON_SIZE;
  });

  return (
    <>
      <Show when={loading()}>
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
      </Show>
      <Show when={!loading()}>
        <div class="settings-modal__overlay" onClick={props.onClose}>
          <div class="settings-modal" onClick={(e) => e.stopPropagation()}>
            <div class="settings-modal__header">
              <h2 class="settings-modal__title">Settings</h2>
              <button class="settings-modal__close" type="button" onClick={props.onClose} title="Close">
                <CloseIcon size={14} />
              </button>
            </div>

            <div class="settings-modal__body">
              <nav class="settings-modal__nav" role="tablist" aria-orientation="vertical" aria-label="Settings sections">
                <button
                  type="button"
                  class={`settings-modal__nav-item ${activeTab() === 'appearance' ? 'active' : ''}`}
                  role="tab"
                  aria-selected={activeTab() === 'appearance'}
                  onClick={() => setActiveTab('appearance')}
                >
                  <PaletteIcon size={16} />
                  <span>Appearance</span>
                </button>
                <button
                  type="button"
                  class={`settings-modal__nav-item ${activeTab() === 'general' ? 'active' : ''}`}
                  role="tab"
                  aria-selected={activeTab() === 'general'}
                  onClick={() => setActiveTab('general')}
                >
                  <SlidersIcon size={16} />
                  <span>General</span>
                </button>
                <button
                  type="button"
                  class={`settings-modal__nav-item ${activeTab() === 'advanced' ? 'active' : ''}`}
                  role="tab"
                  aria-selected={activeTab() === 'advanced'}
                  onClick={() => setActiveTab('advanced')}
                >
                  <WrenchIcon size={16} />
                  <span>Advanced</span>
                </button>
              </nav>

              <div class="settings-modal__content" role="tabpanel">
                {activeTab() === 'appearance' && (
                  <AppearanceTab
                    themeOptions={themeOptions()}
                    currentTheme={currentTheme()}
                    currentFontSize={currentFontSize()}
                    currentIconSize={currentIconSize()}
                    onThemeChange={handleThemeChange}
                    onFontSizeChange={handleFontSizeChange}
                    onIconSizeChange={handleIconSizeChange}
                    onResetTheme={handleResetTheme}
                    onResetFontSize={handleResetFontSize}
                    onResetIconSize={handleResetIconSize}
                    canResetTheme={originalTheme() !== currentTheme()}
                    canResetFontSize={originalFontSize() !== currentFontSize()}
                    canResetIconSize={originalIconSize() !== currentIconSize()}
                  />
                )}
                {activeTab() === 'general' && <GeneralTab />}
                {activeTab() === 'advanced' && <AdvancedTab />}
              </div>
            </div>
          </div>
        </div>
      </Show>
    </>
  );
}

function AppearanceTab(props: {
  themeOptions: string[];
  currentTheme: string | null;
  currentFontSize: number | null;
  currentIconSize: string | null;
  onThemeChange: (theme: string | null) => void;
  onFontSizeChange: (size: number | null) => void;
  onIconSizeChange: (size: string | null) => void;
  onResetTheme: () => void;
  onResetFontSize: () => void;
  onResetIconSize: () => void;
  canResetTheme: boolean;
  canResetFontSize: boolean;
  canResetIconSize: boolean;
}) {
  const fontSizeOptions = [0.75, 0.8, 0.85, 0.9, 1.0, 1.1, 1.2];
  const iconSizeOptions = ['small', 'medium', 'large'];

  return (
    <div>
      <div class="settings-modal__section">
        <h3 class="settings-modal__section-title">Theme</h3>
        <p class="settings-modal__section-description">
          Select a color theme. Changes apply immediately.
        </p>

        <div class="settings-modal__field">
          <label class="settings-modal__label">Theme</label>
          <div class="settings-modal__field-row">
            <SelectField
              options={props.themeOptions}
              optionValue={(opt: string) => opt}
              optionLabel={(opt: string) => capitalize(opt)}
              placeholder="Select theme"
              value={props.currentTheme}
              onChange={props.onThemeChange}
              ariaLabel="Select theme"
            />
            {props.canResetTheme && (
              <Button class="settings-modal__reset-button" onClick={props.onResetTheme}>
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
          <label class="settings-modal__label">Font Size</label>
          <div class="settings-modal__field-row">
            <SelectField
              options={fontSizeOptions}
              optionValue={(opt: number) => opt}
              optionLabel={(opt: number) => `${Math.round(opt * 100)}%`}
              placeholder="Select font size"
              value={props.currentFontSize}
              onChange={props.onFontSizeChange}
              ariaLabel="Select font size"
            />
            {props.canResetFontSize && (
              <Button class="settings-modal__reset-button" onClick={props.onResetFontSize}>
                Reset
              </Button>
            )}
          </div>
        </div>
      </div>

      <div class="settings-modal__section">
        <h3 class="settings-modal__section-title">Toolbar Icons</h3>
        <p class="settings-modal__section-description">
          Size of the icons in toolbars across the application.
        </p>
        <div class="settings-modal__field">
          <label class="settings-modal__label">Icon Size</label>
          <div class="settings-modal__field-row">
            <SelectField
              options={iconSizeOptions}
              optionValue={(opt: string) => opt}
              optionLabel={(opt: string) => capitalize(opt)}
              placeholder="Select icon size"
              value={props.currentIconSize}
              onChange={props.onIconSizeChange}
              ariaLabel="Select icon size"
            />
            {props.canResetIconSize && (
              <Button class="settings-modal__reset-button" onClick={props.onResetIconSize}>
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