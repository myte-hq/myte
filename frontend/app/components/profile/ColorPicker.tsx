export const COLORS = [
    {id: "red", value: "#8B3A3A"},      // Deep burgundy
    {id: "blue", value: "#2C5282"},     // Muted blue
    {id: "green", value: "#4E5B49"},    // Forest green
    {id: "purple", value: "#5A3E7A"},   // Deep purple
    {id: "yellow", value: "#C9A961"},   // Gold/tan
    {id: "black", value: "#1A1A1A"},    // Deep black
] as const;

export type Color = (typeof COLORS)[number]["id"];

type ColorPickerProps = {
  value: Color;
  onChange: (color: Color) => void;
};

export function ColorPicker({ value, onChange}: ColorPickerProps) {
    return (
        <div className="flex items-center gap-1 whitespace-nowrap">
            {COLORS.map((color) => (
                <button
                    key={color.id}
                    type="button"
                    aria-label={`Select ${color.id}`}
                    aria-pressed={value === color.id}
                    onClick={() => onChange(color.id)}
                    style={{ backgroundColor: color.value}}
                    className={`h-6 w-6 shrink-0 rounded-full border-2 cursor-pointer ${
                        value === color.id 
                            ? "border-white ring-2 ring-black" 
                            : "border-black"
                    }`}
                />
            ))}
        </div>
    )
}