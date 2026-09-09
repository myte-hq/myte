import { useState } from "react";
import { useNavigate } from "react-router";
import { supabase } from "~/library/supabase";
import { ColorPicker} from "./ColorPicker";
import type {Color} from "./ColorPicker";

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

    function handleTitleChange(event: React.ChangeEvent<HTMLInputElement>) {
        setSessionTitle(event.target.value);
    }

    async function createSession() {
        try {
            setError(null);

            const base = import.meta.env.VITE_API_BASE || "";

            const { data: { session: authSession } } = await supabase.auth.getSession();

            if (!authSession?.access_token) {
            throw new Error("You must be signed in");
            }

            if (!sessionTitle.trim()) {
                throw new Error("Please enter a session title");
            }

            const response = await fetch(`${base}/sessions`, {
            method: "POST",
            headers: {
                "Content-Type": "application/json", 
                Authorization: `Bearer ${authSession.access_token}`
            },
            body: JSON.stringify({ 
                title: sessionTitle,
                campaign_color: backgroundColor
            }),
        });

        if (!response.ok) {
            const errorBody = await response.text();
            throw new Error(
            `Failed to create session: ${response.status} ${errorBody}`
            );
        }

        const body = await response.json();
        const createdSession = body.result?.session;

        if (!createdSession?.id) {
            throw new Error("The server did not return a session ID");
        }

        setSessionTitle("");
        navigate(`/sessions/${createdSession.id}`);

        } catch (error) {
            const message =
                error instanceof Error ? error.message : "Could not create session";

            setError(message);
            console.error(message);
        }
    }

    return(
        <div className="shrink-0 w-86 aspect-5/7 perspective-[1000px]">
            <div className={`flipcard__content ${isFlipped ? "flipcard__click" : ""}`}>
                <section 
                    style={{ backgroundColor: COLOR_VALUES[backgroundColor] }}
                    className="flipcard__front rounded-2xl border-12 border-black w-86 aspect-5/7 flex flex-col items-start justify-start"
                    >
                        <div className="flex justify-between w-11/12 gap-4 ml-2">
                            <input
                                id="sessionTitle"
                                value={sessionTitle}
                                onChange={handleTitleChange}
                                placeholder="Name your session"
                                required
                                className="h-11/12 flex-1 self-center p-2"
                            />
                            <button onClick={handleClick} className="cursor-pointer">X</button>
                        </div>
                        <div className="flex flex-col w-11/12 items-center mx-auto gap-2">
                            <div className="border-4">
                                <img src="https://unsplash.it/800/500" alt="" />
                            </div>
                            <div className="flex justify-between w-full">
                                <p className="cursor-default">Pick a color</p>
                                <ColorPicker
                                    value={backgroundColor}
                                    onChange={setBackgroundColor}
                                />
                            </div>
                                <button 
                                    type="button" 
                                    onClick={createSession}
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