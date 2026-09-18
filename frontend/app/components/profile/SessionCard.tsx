import { NavLink } from "react-router"
import type { Color } from "./ColorPicker";
import type { Session } from "./SessionCardHolder";
import EditSessionCard from "./EditSessionCard";
import { useEffect, useState } from "react";

interface SessionCardProps {
    session: Session;
    isLink: boolean;
    isSelected: boolean;
    isEditing: boolean;
    isAnotherCardEditing: boolean;

    onEdit: () => void;
    onCancel: () => void;
    onSessionClick?: (session: Session) => void;
    onSessionUpdated?: (updatedSession: Session) => void;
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

export default function SessionCard ({session, isLink, isSelected, isEditing, isAnotherCardEditing, onSessionUpdated, onEdit, onCancel, onSessionClick}: SessionCardProps) {
    const sessionColor = isColor(session.campaign_color)
        ? session.campaign_color
        : "red";

    const [actionsOpen, setActionsOpen] = useState(false)
    const [swapped, setSwapped] = useState(false);
    const [initialOpen, setInitialOpen] = useState(true);
    const [isAnimating, setIsAnimating] = useState(false);
    const [isLockedAnimating, setIsLockedAnimating] = useState(false);

    useEffect(() => {
        if (!isSelected) {
            setActionsOpen(false);
            setIsAnimating(false);
        }
    }, [isSelected]);

    const handleClick = () => {
        if (isAnotherCardEditing) {
            setIsLockedAnimating(true);

            window.setTimeout(() => {
            setIsLockedAnimating(false);
            }, 350);

            return;
        }

        onSessionClick?.(session);
    };

    const cardContent = (
        
            <section 
                style={{ backgroundColor: COLOR_VALUES[sessionColor] }}
                className={`rounded-2xl border-12 border-black w-86 aspect-5/7 flex flex-col items-start justify-start ${isAnotherCardEditing ? "cursor-default" : "cursor-pointer"}`}
            >
                <h1 className="w-11/12 self-center text-left my-1">{session.title}</h1>
                <div className="flex flex-col w-11/12 items-center mx-auto gap-2">
                    <div className="border-4">
                        <img src={session.image ?? "https://unsplash.it/800/500"} alt="" />
                    </div>
                    <div className="flex justify-between w-full">
                        <p className="">Session</p>
                        <img src="/wizard.svg" alt="" className="w-12 h-6"/>
                    </div>
                    <div 
                        style={{ 
                            backgroundColor: "#4B5563",
                            borderWidth: "8px",
                            borderColor: "#374151" 
                        }} 
                        className="py-1 px-2 h-40 w-full text-left"
                    >
                        <p className="text-left">{session.content ?? "Placeholder Description"}</p>
                    </div>
                    <p className="text-l">{session.character_id ?? ""}</p>
                </div>
            </section>
    )

    if (isLink) {
        return (
            <NavLink
            to={`/sessions/${session.id}`}
            >
                {cardContent}
            </NavLink>
        )
    }
    return (
        <div className="group relative w-86 shrink-0 aspect-5/7">
            <div className="relative h-full w-full">
                <div className={`shuffle-card relative z-1
                    ${actionsOpen ? "selected" : ""}
                    ${swapped ? "is-swapped" : ""}
                    ${isAnimating ? "is-animating" : ""}
                    ${isLockedAnimating ? "card-locked" : ""}
                `}>
                    <div className="absolute inset-0 card-wrapper card-a-wrapper">
                        <button
                            type="button"
                            onClick={() => {
                                handleClick();
                                if (isAnotherCardEditing) return;
                                
                                setActionsOpen((open) => !open)
                                onSessionClick?.(session);
                                }}
                                aria-pressed={isSelected}
                                aria-expanded={actionsOpen}
                                className={`session-card ${actionsOpen
                                    ? "selected"
                                    : ""
                                }
                            `}
                        >
                            {cardContent}
                        </button>
                    </div>
                
                    <div className="absolute inset-0 card-wrapper card-b-wrapper">
                        <EditSessionCard 
                            session={session} 
                            onCancel={() => setSwapped(false)}
                            onSaved={(updatedSession) => {
                            setSwapped(false);
                            onSessionUpdated?.(updatedSession);
                            // nok ikke den pæneste måde at gøre det, men det er min metode til at sætte mit editingId = null
                            onCancel();
                        }}
                            />
                    </div>
                </div>
                <div
                    className={`card-actions absolute top-[85%] left-0 flex w-full justify-between px-2
                    transition-all duration-100 ease-out
                    ${
                        actionsOpen && initialOpen
                        ?
                            actionsOpen && swapped
                            ? "pointer-events-auto show-buttons"
                            : "pointer-events-none hide-buttons"
                        :"show-button-first"
                    }`}>
                    <button 
                    type="submit"
                    form={`edit-session-${session.id}`}
                    className="flex h-14 w-40 shrink-0 items-center justify-center rounded-4xl border-6 border-[#334C38]/80 bg-[#54745B] text-l leading-none inset-shadow-[2px_4px_4px_0_rgba(255,255,255,0.25)] cursor-pointer">
                        Save
                    </button>
                    <button type="button" onClick={() => {setSwapped(false); onCancel()}} className="flex h-14 w-40 shrink-0 items-center justify-center rounded-4xl border-6 border-[#334C38]/80 bg-[#C45142] text-l leading-none inset-shadow-[2px_4px_4px_0_rgba(255,255,255,0.25)] cursor-pointer">
                        Cancel
                    </button>
                </div>
                <div
                    className={`card-actions absolute top-[85%] left-0 flex w-full justify-between px-2
                    transition-all duration-100 ease-out
                    ${
                        actionsOpen && initialOpen
                            ? "show-buttons-first"
                            : 
                                actionsOpen && !swapped
                                ? "pointer-events-auto show-buttons"
                                : "pointer-events-none hide-buttons"
                            
                    }`}>
                    <NavLink to={`/sessions/${session.id}`} className="flex h-14 w-40 shrink-0 items-center justify-center rounded-4xl border-6 border-[#334C38]/80 bg-[#54745B] text-l leading-none inset-shadow-[2px_4px_4px_0_rgba(255,255,255,0.25)] cursor-pointer">
                        Go to session
                    </NavLink>
                    <button type="button" onClick={() => {setSwapped(true); onEdit(); setIsAnimating(true)}} className="flex h-14 w-40 shrink-0 items-center justify-center rounded-4xl border-6 border-[#334C38]/80 bg-[#C45142] text-l leading-none inset-shadow-[2px_4px_4px_0_rgba(255,255,255,0.25)] cursor-pointer">
                        Edit session
                    </button>
                </div> 
            </div>
        </div>
    )
}