import { ColorPicker } from "./ColorPicker";
import type { Color } from "./ColorPicker";

type SessionEditorProps = {
    sessionTitle: string;
    backgroundColor: Color;

    onTitleChange: (title: string) => void;
    onBackgroundColorChange: (color: Color) => void;

    showCloseButton: boolean;
    requiredTitle?: boolean
    onClose?: () => void;
};

export default function SessionEditor({
    sessionTitle,
    backgroundColor,
    onTitleChange,
    onBackgroundColorChange,
    showCloseButton,
    requiredTitle,
    onClose    
}: SessionEditorProps) {
    return (
        <>
            <div className="flex justify-between w-11/12 gap-4 mx-auto">
                <input
                    id="sessionTitle"
                    value={sessionTitle}
                    onChange={(e) => onTitleChange(e.target.value)}
                    placeholder="Name your session"
                    required={requiredTitle}
                    className="h-11/12 flex-1 self-center p-1 border my-0.5 rounded-sm" />
                     {showCloseButton && (
                        <button type="button" onClick={onClose} className=" text-2xl cursor-pointer">
                            X
                        </button>
                     )}
            </div>
            <div className="flex flex-col w-11/12 items-center mx-auto gap-2">
                <div className="border-4">
                    <img src="https://unsplash.it/800/500" alt="" />
                </div>
                <div className="flex justify-between w-full">
                    <p className="cursor-default">Pick a color</p>
                    <ColorPicker
                        value={backgroundColor}
                        onChange={onBackgroundColorChange}
                    />
                </div>
            </div>
        </>
    )
}