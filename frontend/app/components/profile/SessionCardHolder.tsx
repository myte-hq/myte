import SessionCard from "./SessionCard";
import AddSessionCard from "./AddSessionCard";
import { useState } from "react";

export interface Session {
    id: string;
    title: string;
    image: string;
    content: string;
    campaign_color?: string;
    character_id: string;
}

interface SessionCardHolderProps {
    sessions: Session[];
    isLink: boolean;
    selectedSessionId?: string | null;
    showAddSession?: boolean;
    onSessionClick?: (session: Session) => void;
    onSessionUpdated?: (updatedSession: Session) => void;
}

export default function SessionCardHolder ({
    sessions,
    isLink, 
    selectedSessionId,
    showAddSession = false,
    onSessionClick,
    onSessionUpdated
}: SessionCardHolderProps) {
      const shouldShowAddSession = showAddSession || sessions.length === 0;
      const [editingId, setEditingId] = useState<string | null>(null);

    return (
        <div className="flex m-8 h-full gap-4 overflow-y-auto items-center">
            {sessions.map((session) => (
                <SessionCard 
                    key={session.id} 
                    session={session} 
                    isLink={isLink}
                    isSelected={session.id === selectedSessionId}
                    onSessionClick={onSessionClick}
                    isEditing={editingId === session.id}
                    isAnotherCardEditing={
                        editingId !== null && editingId !== session.id
                    }
                    onEdit={() => setEditingId(session.id)}
                    onCancel={() => setEditingId(null)}
                    onSessionUpdated={onSessionUpdated}
                />
            ))}
            {shouldShowAddSession && <AddSessionCard />}
        </div>
    )
}