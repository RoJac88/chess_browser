import { formatThemeName } from "../../themes";
import { capitalize } from "../../utils";
import { Button } from "../ui/Button";
import { Field } from "../ui/Field";
import { Section } from "../ui/Section";
import { SelectField } from "../ui/SelectField";

export function AppearanceTab(props: {
	lightThemeOptions: string[];
	darkThemeOptions: string[];
	currentThemeMode: string;
	currentLightTheme: string;
	currentDarkTheme: string;
	currentFontSize: number | null;
	currentIconSize: string | null;
	onThemeModeChange: (mode: string | null) => void;
	onLightThemeChange: (theme: string | null) => void;
	onDarkThemeChange: (theme: string | null) => void;
	onFontSizeChange: (size: number | null) => void;
	onIconSizeChange: (size: string | null) => void;
	onResetTheme: () => void;
	onResetFontSize: () => void;
	onResetIconSize: () => void;
	canResetTheme: boolean;
	canResetFontSize: boolean;
	canResetIconSize: boolean;
}) {
	const themeModeOptions = ["light", "dark", "system"];
	const fontSizeOptions = [
		0.75, 0.8, 0.85, 0.9, 0.95, 1.0, 1.05, 1.1, 1.15, 1.2,
	];
	const iconSizeOptions = ["small", "medium", "large"];

	return (
		<div>
			<Section
				title="Theme"
				description="Choose whether to follow the system color scheme and which themes to use in light and dark mode. Changes apply immediately."
			>
				<Field
					label="Theme Mode"
					action={
						props.canResetTheme && (
							<Button class="field__action-button" onClick={props.onResetTheme}>
								Reset
							</Button>
						)
					}
				>
					<SelectField
						options={themeModeOptions}
						optionValue={(opt: string) => opt}
						optionLabel={(opt: string) => capitalize(opt)}
						placeholder="Select theme mode"
						value={props.currentThemeMode}
						onChange={props.onThemeModeChange}
						ariaLabel="Select theme mode"
					/>
				</Field>

				<Field label="Light Theme">
					<SelectField
						options={props.lightThemeOptions}
						optionValue={(opt: string) => opt}
						optionLabel={(opt: string) => formatThemeName(opt)}
						placeholder="Select light theme"
						value={props.currentLightTheme}
						onChange={props.onLightThemeChange}
						ariaLabel="Select light theme"
					/>
				</Field>

				<Field label="Dark Theme">
					<SelectField
						options={props.darkThemeOptions}
						optionValue={(opt: string) => opt}
						optionLabel={(opt: string) => formatThemeName(opt)}
						placeholder="Select dark theme"
						value={props.currentDarkTheme}
						onChange={props.onDarkThemeChange}
						ariaLabel="Select dark theme"
					/>
				</Field>
			</Section>

			<Section
				title="Font Size"
				description="Base font size for the application."
			>
				<Field
					label="Font Size"
					action={
						props.canResetFontSize && (
							<Button
								class="field__action-button"
								onClick={props.onResetFontSize}
							>
								Reset
							</Button>
						)
					}
				>
					<SelectField
						options={fontSizeOptions}
						optionValue={(opt: number) => opt}
						optionLabel={(opt: number) => `${Math.round(opt * 100)}%`}
						placeholder="Select font size"
						value={props.currentFontSize}
						onChange={props.onFontSizeChange}
						ariaLabel="Select font size"
					/>
				</Field>
			</Section>

			<Section
				title="Toolbar Icons"
				description="Size of the icons in toolbars across the application."
			>
				<Field
					label="Icon Size"
					action={
						props.canResetIconSize && (
							<Button
								class="field__action-button"
								onClick={props.onResetIconSize}
							>
								Reset
							</Button>
						)
					}
				>
					<SelectField
						options={iconSizeOptions}
						optionValue={(opt: string) => opt}
						optionLabel={(opt: string) => capitalize(opt)}
						placeholder="Select icon size"
						value={props.currentIconSize}
						onChange={props.onIconSizeChange}
						ariaLabel="Select icon size"
					/>
				</Field>
			</Section>
		</div>
	);
}
