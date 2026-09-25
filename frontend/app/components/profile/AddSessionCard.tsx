import { useState } from "react";
import { useNavigate } from "react-router";
import type {Color} from "./ColorPicker";
import SessionEditor from "./SessionEditor";

const COLOR_VALUES: Record<Color, string> = {
  red: "#8B3A3A",      // Deep burgundy
  blue: "#2C5282",     // Muted blue
  green: "#4E5B49",    // Forest green
  purple: "#5A3E7A",   // Deep purple
  yellow: "#C9A961",   // Gold/tan
  black: "#1A1A1A",    // Deep black
};

export default function AddSessionCard () {
    const [isFlipped, setIsFlipped] = useState(true);
    const [sessionTitle, setSessionTitle] = useState("");
    const [error, setError] = useState<string | null>(null);
    const [backgroundColor, setBackgroundColor] = useState<Color>("red");
    const navigate = useNavigate();

    function handleClick() {
        setIsFlipped((current) => {
            if(current === true) {
                //Skal den nulstille ting når man canceller? 
                setSessionTitle("");
                setBackgroundColor("red");
            }
        return !current;
        });
    }

    return(
        <div className="shrink-0 w-86 aspect-5/7 perspective-[1000px]">
            <div className={`flipcard__content ${isFlipped ? "flipcard__click" : ""}`}>
                <section 
                style={{ backgroundColor: COLOR_VALUES[backgroundColor] }}
                className="flipcard__front rounded-2xl border-12 border-black w-86 aspect-5/7 flex flex-col items-start justify-start"
                >
                    <div className="mb-2 w-full">
                        <SessionEditor
                            sessionTitle={sessionTitle}
                            backgroundColor={backgroundColor}
                            onTitleChange={setSessionTitle}
                            onBackgroundColorChange={setBackgroundColor}
                            showCloseButton={true}
                            requiredTitle={true}
                            onClose={handleClick}
                        />
                    </div>
                    <div className="flex flex-col w-11/12 items-center mx-auto gap-2">
                            <button 
                                type="button" 
                                style={{ 
                                backgroundColor: "#4B5563",
                                borderWidth: "8px",
                                borderColor: "#374151" 
                            }} 
                            className="h-40 w-full text-2xl cursor-pointer">
                                Create New Session
                            </button>
                            {error ? ( <p className="text-red-600">{error}</p>) 
                                : ( <p className="cursor-default">New Session</p> )}
                    </div>
                </section>
                <button type="button" onClick={handleClick} className="flipcard__back cursor-pointer">
                    <section 
                        className="rounded-3xl w-86 aspect-5/7 flex flex-col items-center justify-center">
                            <img src="/CardBack.svg" alt="" className="w-full h-full"/>
                    </section>
                </button>
            </div>
        </div>
    )
}