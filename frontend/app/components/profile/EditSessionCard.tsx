import { useState } from "react";
import { useParams } from "react-router";
import { supabase } from "~/library/supabase";
import type {Color} from "./ColorPicker";
import type { Session } from "./SessionCardHolder";
import SessionEditor from "./SessionEditor";

interface EditSessionCardProps {
    session: Session;
    onCancel: () => void;
    onSaved?: () => void;
}

const COLOR_VALUES: Record<Color, string> = {
  red: "#8B3A3A",      // Deep burgundy
  blue: "#2C5282",     // Muted blue
  green: "#4E5B49",    // Forest green
  purple: "#5A3E7A",   // Deep purple
  yellow: "#C9A961",   // Gold/tan
  black: "#1A1A1A",    // Deep black
};

function isColor(value: string | undefined): value is Color {
    return value !== undefined && value in COLOR_VALUES;
}

export default function EditSessionCard ({
    session,
    onCancel,
    onSaved
}: EditSessionCardProps) {
    const sessionColor = isColor(session.campaign_color)
        ? session.campaign_color
        : "red";

    const [sessionTitle, setSessionTitle] = useState(session.title);
    const [error, setError] = useState<string | null>(null);
    const [backgroundColor, setBackgroundColor] =
    useState<Color>(sessionColor);

    async function EditSession() {
        try {
            setError(null);

            const base = import.meta.env.VITE_API_BASE || "";

            const { data: { session: authSession } } = await supabase.auth.getSession();

            if (!authSession?.access_token) {
            throw new Error("You must be signed in");
            }

            const title = sessionTitle.trim() || session.title;

            const response = await fetch(`${base}/sessions/${session.id}`, {
            method: "PATCH",
            headers: {
                "Content-Type": "application/json", 
                Authorization: `Bearer ${authSession.access_token}`
            },
            body: JSON.stringify({ 
                title,
                campaign_color: backgroundColor
            }),
        });

        if (!response.ok) {
            const errorBody = await response.text();
            throw new Error(
            `Failed to edit session: ${response.status} ${errorBody}`
            );
        }

        const body = await response.json();
        const editedSession = body.result?.session;

        if (!editedSession?.id) {
            throw new Error("The server did not return a session ID");
        }

        setSessionTitle("");
        onSaved?.();

        } catch (error) {
            const message =
                error instanceof Error ? error.message : "Could not edit session";

            setError(message);
            console.error(message);
        }
    }

    return(
        <form 
            id={`edit-session-${session.id}`}
            onSubmit={(event) => {
            event.preventDefault();
            void EditSession();
            }}
            style={{ backgroundColor: COLOR_VALUES[sessionColor] }}
            className="rounded-2xl border-12 border-black w-86 aspect-5/7 flex flex-col items-start justify-start"
            >
            <div className="mb-2 w-full">
                <SessionEditor
                    sessionTitle={sessionTitle}
                    backgroundColor={backgroundColor}
                    onTitleChange={setSessionTitle}
                    onBackgroundColorChange={setBackgroundColor}
                    showCloseButton={false}
                    requiredTitle={false}
                />
            </div>
            <div className="flex flex-col w-11/12 items-center mx-auto gap-2">
                <div 
                    style={{ 
                    backgroundColor: "#4B5563",
                    borderWidth: "8px",
                    borderColor: "#374151" 
                }} 
                className="py-1 px-2 h-40 w-full">
                    Edit session
                </div>
                {error ? ( <p className="text-red-600">{error}</p>) 
                    : ( <p className="cursor-default">Edit Session</p> )}
            </div>
        </form>
    )
}