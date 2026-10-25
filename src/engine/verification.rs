use super::*;

pub(super) fn process_verification(
    index: usize,
    config: &AppConfig,
    target: &TargetConfig,
    session_id: String,
    checked_at: DateTime<Utc>,
    message: &SessionMessage,
    deps: &EngineDeps,
) -> TargetUpdate {
    let sessions_dir = target.data_dir.join("sessions");
    let assistant_reported_completion = heuristics::content_indicates_completion(&message.content);
    // Check if we're awaiting verification in a separate session
    if target.awaiting_verification {
        let Some(verification_id) = &target.verification_session_id else {
            // No verification session but awaiting flag is set — clear it
            let mut next_target = target.clone();
            next_target.awaiting_verification = false;
            next_target.verification_session_id = None;
            return update_with_message(
                index,
                session_id,
                checked_at,
                &message,
                Some(false),
                None,
                None,
                Some(next_target),
                TargetDecision::Skipped("verification session missing".to_owned()),
            );
        };

        // Check for timeout — 60 minute hard cap on verification session
        if let Some(started) = target.verification_started_at {
            let elapsed = checked_at.signed_duration_since(started).num_seconds();
            if elapsed >= 3600 {
                // Kill the timed-out verification session
                let _ = (deps.kill_chat)(&config.chatbot_ctl_path, verification_id);

                // Re-send the verification prompt to a new session
                let new_verification_name = format!("{} - VERIFY", target.name);
                let new_verification_id = match (deps.create_chat)(
                    &config.chatbot_ctl_path,
                    &target.provider,
                    &new_verification_name,
                ) {
                    Ok(id) => id,
                    Err(error) => {
                        let mut next_target = target.clone();
                        next_target.awaiting_verification = false;
                        next_target.verification_session_id = None;
                        next_target.verification_started_at = None;
                        return update_with_message(
                            index,
                            session_id,
                            checked_at,
                            &message,
                            Some(false),
                            Some(target.build_docs_completed),
                            None,
                            Some(next_target),
                            TargetDecision::Error(format!(
                                "verification timeout, failed to create new session: {error}"
                            )),
                        );
                    }
                };

                let verification_prompt = "Use sequential thinking -- fully assess the codebase and relay if the design doc was fully implemented. Emit a \"Next Steps:\" section if the design was not completed.";
                match (deps.send_continue)(
                    &config.chatbot_ctl_path,
                    &target.provider,
                    &new_verification_id,
                    verification_prompt,
                ) {
                    Ok(()) => {
                        let mut next_target = target.clone();
                        next_target.verification_session_id = Some(new_verification_id);
                        next_target.verification_started_at = Some(checked_at);
                        return update_with_message(
                            index,
                            session_id,
                            checked_at,
                            &message,
                            Some(false),
                            None,
                            None,
                            Some(next_target),
                            TargetDecision::Sent,
                        );
                    }
                    Err(error) => {
                        let mut next_target = target.clone();
                        next_target.awaiting_verification = false;
                        next_target.verification_session_id = None;
                        next_target.verification_started_at = None;
                        return update_with_message(
                            index,
                            session_id,
                            checked_at,
                            &message,
                            Some(false),
                            Some(target.build_docs_completed),
                            None,
                            Some(next_target),
                            TargetDecision::Error(format!(
                                "verification timeout, failed to re-send: {error}"
                            )),
                        );
                    }
                };
            }
        }

        // Load last message from verification session
        let verification_path = sessions_dir.join(format!("{verification_id}.json"));
        let verification_message = match (deps.load_last_message)(&verification_path) {
            Ok(Some(msg)) => msg,
            Ok(None) => {
                return update_with_message(
                    index,
                    session_id,
                    checked_at,
                    &message,
                    Some(false),
                    None,
                    None,
                    None,
                    TargetDecision::Skipped("verification session has no messages yet".to_owned()),
                );
            }
            Err(error) => {
                return update_with_message(
                    index,
                    session_id,
                    checked_at,
                    &message,
                    Some(false),
                    None,
                    None,
                    None,
                    TargetDecision::Error(format!("failed to load verification message: {error}")),
                );
            }
        };

        let verif_completion =
            heuristics::content_indicates_completion(&verification_message.content);
        let verif_next_steps =
            heuristics::content_mentions_next_step(&verification_message.content);

        // Rename the main session based on verification result
        let main_name = format!(
            "{} - {}",
            target.name,
            if verif_completion && !verif_next_steps {
                "PASS"
            } else if verif_next_steps || verif_completion {
                "FAIL"
            } else {
                "CHECK"
            }
        );
        let _ = (deps.rename_chat)(&config.chatbot_ctl_path, &session_id, &main_name);

        // Also rename verification session
        let verif_name = format!("{} - VERIFY", target.name,);
        let _ = (deps.rename_chat)(&config.chatbot_ctl_path, verification_id, &verif_name);

        if verif_next_steps || (verif_completion && !verif_next_steps) {
            // Verification failed — assistant reported more work needed
            if target.current_iteration >= target.max_iterations {
                let mut next_target = target.clone();
                next_target.awaiting_verification = false;
                next_target.verification_session_id = None;
                return update_with_message(
                    index,
                    session_id,
                    checked_at,
                    &message,
                    Some(false),
                    None,
                    None,
                    Some(next_target),
                    TargetDecision::Skipped(
                        "verification failed and max iterations reached".to_owned(),
                    ),
                );
            }

            let mut next_target = target.clone();
            next_target.awaiting_verification = false;
            next_target.verification_session_id = None;
            next_target.build_docs_completed = false;
            config::advance_iteration(&mut next_target);
            let validation_issues = config::validate_bootstrap_target(&next_target);
            if let Some(issue) = validation_issues.into_iter().next() {
                return update_with_message(
                    index,
                    session_id,
                    checked_at,
                    &message,
                    Some(false),
                    None,
                    None,
                    Some(next_target),
                    TargetDecision::Skipped(format!(
                        "verification failed but next iteration invalid: {issue}"
                    )),
                );
            }

            // Send next iteration bootstrap
            return match (deps.send_continue)(
                &config.chatbot_ctl_path,
                &next_target.provider,
                &session_id,
                &config::build_docs_prompt(&config.default_build_docs_prompt, &next_target),
            ) {
                Ok(()) => {
                    let mut final_target = next_target;
                    final_target.build_docs_completed = true;
                    update_with_message(
                        index,
                        session_id,
                        checked_at,
                        &message,
                        Some(false),
                        Some(true),
                        None,
                        Some(final_target),
                        TargetDecision::Sent,
                    )
                }
                Err(error) => update_with_message(
                    index,
                    session_id,
                    checked_at,
                    &message,
                    Some(false),
                    Some(target.build_docs_completed),
                    None,
                    None,
                    TargetDecision::Error(error.to_string()),
                ),
            };
        }

        // Verification passed — design was fully implemented
        let mut next_target = target.clone();
        next_target.awaiting_verification = false;
        next_target.verification_session_id = None;
        return update_with_message(
            index,
            session_id,
            checked_at,
            &message,
            Some(false),
            None,
            None,
            Some(next_target),
            TargetDecision::Skipped("verification passed — design fully implemented".to_owned()),
        );
    }

    // Not awaiting verification — normal flow
    if target.build_docs_before_continue
        && target.auto_increment_iterations
        && assistant_reported_completion
    {
        // Create a new verification session
        let verification_name = format!("{} - VERIFY", target.name);
        let verification_id = match (deps.create_chat)(
            &config.chatbot_ctl_path,
            &target.provider,
            &verification_name,
        ) {
            Ok(id) => id,
            Err(error) => {
                return update_with_message(
                    index,
                    session_id,
                    checked_at,
                    &message,
                    Some(false),
                    Some(target.build_docs_completed),
                    None,
                    None,
                    TargetDecision::Error(format!(
                        "failed to create verification session: {error}"
                    )),
                );
            }
        };

        let verification_prompt = "Use sequential thinking -- fully assess the codebase and relay if the design doc was fully implemented. Emit a \"Next Steps:\" section if the design was not completed.";

        return match (deps.send_continue)(
            &config.chatbot_ctl_path,
            &target.provider,
            &verification_id,
            verification_prompt,
        ) {
            Ok(()) => {
                let mut next_target = target.clone();
                next_target.awaiting_verification = true;
                next_target.verification_session_id = Some(verification_id);
                next_target.verification_started_at = Some(checked_at);
                update_with_message(
                    index,
                    session_id,
                    checked_at,
                    &message,
                    Some(false),
                    None,
                    None,
                    Some(next_target),
                    TargetDecision::Sent,
                )
            }
            Err(error) => update_with_message(
                index,
                session_id,
                checked_at,
                &message,
                Some(false),
                Some(target.build_docs_completed),
                None,
                None,
                TargetDecision::Error(error.to_string()),
            ),
        };
    }

    unreachable!("verification called without an active verification flow")
}
