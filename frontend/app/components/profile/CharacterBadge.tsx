type Character = {
    id: string;
    character_id: string | null;
    image: string | null;
    title: string;
    content: string;
}

interface CharacterBadgeProps {
    character: Character;
    isSelected: boolean;
    onCharacterClick: (character: Character) => void;
}

export default function CharacterBadge({
    character,
    isSelected,
    onCharacterClick,
}: CharacterBadgeProps) {
    if (character.character_id == null) {
        return null;
    }
    return (
        <button 
        type="button"
        onClick={() => onCharacterClick(character)}
        aria-pressed={isSelected}
        className={`character-badge ${isSelected ? "selected" : ""} flex flex-col w-80 items-center overflow-hidden`}>
            <div className="flex border-4 border-black w-3/5 justify-center rounded-t-2xl h-50 overflow-hidden">
                <img
                src={character.image ?? "/wizard-full.svg"}
                alt={character.character_id}
                className="w-full h-full object-cover object-[center_25%] character-image"
                />
            </div>
            <div className="banner w-full h-20">
                <p className="text-center text-xl text-black">{character.character_id ?? "Char Name"}</p>
            </div>
        </button>
    )
}