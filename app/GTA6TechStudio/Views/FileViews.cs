using GTA6TechStudio.Services;

namespace GTA6TechStudio.Views;

/// <summary>An opened file in the File Editor: the code, the words or the pictures of it.</summary>
public interface IFileView
{
    GameFile File { get; }
    bool Changed { get; }
    event Action? StateChanged;
    Task LoadAsync();
    /// <summary>Writes the edits into the mod's folder. Throws with what is wrong when the file can't be saved as it is.</summary>
    Task SaveAsync();
    void Undo();
    void Redo();
    bool CanUndo { get; }
    bool CanRedo { get; }
    void Find();
}
