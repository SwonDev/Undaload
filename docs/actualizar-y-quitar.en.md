# Update and remove

[Español](actualizar-y-quitar.md)

## It updates itself

Once a day it checks GitHub for another version. If there is one, it downloads it, checks the signature of the package and of the app, which must be this project's own (they aren't Apple's), tries it with a copy of your data and installs it when you quit the app. It does not ask or interrupt.

- **If the new one won't open, hangs or quits right at the start**, the previous one comes back with your data as it was, and you are told.
- **If it fails later, or no copy of the previous one is left, it does not come back by itself.** [Download the earlier one from Releases](#going-back-to-an-earlier-version): your data is not touched.
- **If the signature doesn't match, the download drops, you're out of disk space or you're offline**, nothing is touched. Settings says what happened.
- **It never installs an older version** than the one you have, except the previous one if the new one does not start. [How far this goes](../.github/SECURITY.md#how-far-updates-go).

In **Settings** you can check now, start using the one that is ready, or turn it off. That turns it off for the app: the programs it uses, such as the antivirus, keep updating themselves. With it off, download new versions by hand from [here](https://github.com/SwonDev/Undaload/releases/latest): drag the new one to Applications and replace the other. Your data is not touched.

If you open it from the `.dmg` it cannot update: move it to Applications.

## Going back to an earlier version

They are all still in [Releases](https://github.com/SwonDev/Undaload/releases). First, make a copy in **Settings › A backup for another Mac**: an old version may not understand the data of a newer one, and then it will not open it. Turn updates off or it will go back to the latest.

## Removing it

In **Settings › Uninstall Undaload**. It moves the app, its data, the programs it downloaded and the assistant's model to the Trash, and you get that space back when you empty it. Its Keychain keys are deleted for good. **What you downloaded stays** in `~/Downloads/Undaload`.

If you have already dragged it to the Trash by hand, this is left:

| What | Where |
|---|---|
| Data, the programs it uses and the assistant’s model | `~/Library/Application Support/Undaload` |
| Keys, if you saved any | Keychain Access, look for `es.undaload.app` |
| What you downloaded | `~/Downloads/Undaload` |
