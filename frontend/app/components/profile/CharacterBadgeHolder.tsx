import CharacterBadge from "./CharacterBadge";

type Character = {
    id: string;
    character_id: string | null;
    image: string | null;
    title: string;
    content: string;
}

interface CharacterBadgeHolderProps {
    characters: Character[];
    selectedCharacterId: string | null;
    onCharacterClick: (character: Character) => void;
}

export default function CharacterBadgeHolder ({
    characters,
    selectedCharacterId,
    onCharacterClick,
}: CharacterBadgeHolderProps) {

    return (
        characters.length === 0 ? (
            <section className="flex flex-col h-full justify-center content-center gap-6">
                <h1 className="text-3xl">No characters yet. Get playing!</h1>
                <img src="/Wizard-sad.svg" alt="" className="h-3/4"/>
                <p className="text-2xl">Create new session and your character is born</p>
            </section>
        ) : (
            <div className="flex m-8 gap-4 overflow-auto">
                {characters.map((character) => (
                    <CharacterBadge 
                        key={character.id} 
                        character={character} 
                        isSelected={character.id === selectedCharacterId}
                        onCharacterClick={onCharacterClick}
                    />
                ))}
            </div>
        )
    )
}