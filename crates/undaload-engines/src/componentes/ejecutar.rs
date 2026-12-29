use super::*;

/// macOS no ha dejado encerrarlo: el programa no ha llegado a empezar, así que no se sabe nada de él. No está roto, y volver a
/// descargarlo no cambia nada.
#[derive(Debug)]
pub(super) struct NoArranca;

impl std::fmt::Display for NoArranca {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("macOS no le ha dejado arrancar")
    }
}

impl std::error::Error for NoArranca {}

impl NoArranca {
    /// Lo que devuelve `sandbox-exec` cuando es él quien no puede (`EX_OSERR`); el programa puede acabar con el mismo número.
    const NO_PUEDE: i32 = 71;

    /// ¿Es eso lo que ha pasado? Con el mismo número dice también que el programa no se puede ejecutar, porque falta, no tiene permiso o
    /// es de otro procesador: eso sí se arregla poniéndolo otra vez.
    pub(super) fn mirar(
        programa: &Path,
        salida: std::process::Output,
    ) -> Result<std::process::Output> {
        let errores = String::from_utf8_lossy(&salida.stderr);
        if salida.status.code() == Some(Self::NO_PUEDE)
            && errores.trim_start().starts_with("sandbox-exec: ")
            && !errores.contains("execvp() of ")
        {
            undaload_sistema::diario::anotar(
                "motor",
                format_args!("{} no arranca: {}", programa.display(), errores.trim()),
            );
            return Err(Self.into());
        }
        Ok(salida)
    }

    pub(super) fn es(error: &(dyn std::error::Error + Send + Sync + 'static)) -> bool {
        error.is::<Self>()
    }
}

/// Lo ejecuta encerrado y dice lo que ha contado, si ha acabado bien.
pub(super) async fn ejecutar_version(binario: &Path, args: &[&str]) -> Result<String> {
    let mesa = muestras::Mesa::nueva()?;
    let salida = muestras::encerrado(binario, &mesa.0, &[], args).await?;
    if !salida.status.success() {
        let err = String::from_utf8_lossy(&salida.stderr);
        return Err(crate::fallos::ajeno(
            "Una herramienta del antivirus ha fallado",
            format_args!("{} ({}): {}", binario.display(), salida.status, err.trim()),
        ));
    }
    Ok(lo_dicho(&salida))
}

/// Como [`ejecutar_version`], aunque acabe con un código distinto de 0: `amuled --version` devuelve 255 tras
/// imprimir su versión.
pub(super) async fn ejecutar_version_tolerante(binario: &Path, args: &[&str]) -> Result<String> {
    let mesa = muestras::Mesa::nueva()?;
    Ok(lo_dicho(
        &muestras::encerrado(binario, &mesa.0, &[], args).await?,
    ))
}

fn lo_dicho(salida: &std::process::Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&salida.stdout),
        String::from_utf8_lossy(&salida.stderr)
    )
}

pub(super) fn asegurar_ejecutable(ruta: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(ruta)?.permissions();
        perms.set_mode(perms.mode() | 0o755);
        std::fs::set_permissions(ruta, perms)?;
    }
    Ok(())
}
