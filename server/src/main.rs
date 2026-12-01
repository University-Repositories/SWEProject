use server::{
    app::{AppState, router},
    config::Config,
    connect_db,
};
use std::{error::Error, io};

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    // load local env if present
    match dotenvy::dotenv() {
        Ok(_) => {}
        Err(dotenvy::Error::Io(error)) if error.kind() == io::ErrorKind::NotFound => {}
        Err(_) => return Err("unable to read local environment file".into()),
    }
    let config = Config::from_env()?;
    // fail on boot instead of serving blank pages when the frontend build is missing
    let missing_frontend = config
        .static_dir
        .as_ref()
        .is_some_and(|dir| !dir.join("index.html").is_file());
    if missing_frontend {
        return Err("STATIC_DIR must point at the built frontend (no index.html there)".into());
    }
    // connect db before accepting requests
    let pool = connect_db(&config)
        .await
        .map_err(|_| io::Error::other("database connection failed"))?;
    // i want the acct tables ready before serving requests
    data_management::run_migrations(&pool)
        .await
        .map_err(|_| io::Error::other("database migration failed"))?;
    let listener = tokio::net::TcpListener::bind(config.bind_address).await?;
    println!("server listening on {}", listener.local_addr()?);
    if let Some(dir) = &config.static_dir {
        println!("serving the frontend from {}", dir.display());
    }
    axum::serve(
        listener,
        router(AppState {
            pool: pool.clone(),
            config,
        }),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;
    pool.close().await;
    Ok(())
}

// ctrl c locally, SIGTERM when a container host stops the server
async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }
}
