type Character = {
    id: string;
    character_id: string | null;
    image: string | null;
    title: string;
    content: string;
}

interface CharacterBadgeProps {
    character: Character;
    onCharacterClick: (character: Character) => void;
}

export default function CharacterBadge({
    character,
    onCharacterClick,
}: CharacterBadgeProps) {
    if (character.character_id == null) {
        return null;
    }
    return (
        <button onClick={() => onCharacterClick(character)} className=" flex flex-col w-80 items-center overflow-hidden cursor-pointer">
            <div className="flex border-4 border-black w-3/5 justify-center rounded-t-2xl h-50 overflow-hidden">
                <img
                src={character.image ?? "/wizard-full.svg"}
                alt={character.character_id}
                className="w-full h-full object-cover object-[center_25%]"
                />
            </div>
            <div className="banner w-full h-20">
                <p className="text-center text-xl text-black">{character.character_id ?? "Char Name"}</p>
            </div>
        </button>
    )
}