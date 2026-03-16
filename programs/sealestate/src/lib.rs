use anchor_lang::prelude::*;

declare_id!("FqkQiqymxZZn7oGtudTte5TtVCsx8GE8t7Tbomdz7noB");

#[program]
pub mod sealestate {
    use super::*;

    pub fn create_auction(
        ctx: Context<CreateAuction>,
        property_id: String,
        description: String,
        min_bid: u64,
        duration: i64,
    ) -> Result<()> {
        let auction = &mut ctx.accounts.auction;
        let clock = Clock::get()?;

        require!(min_bid > 0, AuctionError::InvalidMinBid);
        require!(duration > 0, AuctionError::InvalidDuration);
        require!(property_id.len() <= 64, AuctionError::PropertyIdTooLong);
        require!(description.len() <= 200, AuctionError::DescriptionTooLong);

        auction.seller      = ctx.accounts.seller.key();
        auction.property_id = property_id;
        auction.description = description;
        auction.min_bid     = min_bid;
        auction.start_time  = clock.unix_timestamp;
        auction.end_time    = clock.unix_timestamp + duration;
        auction.is_active   = true;
        auction.winner      = Pubkey::default();
        auction.winning_bid = 0;
        auction.bid_count   = 0;
        auction.bump        = ctx.bumps.auction;

        msg!("Auction created!");
        msg!("Property: {}", auction.property_id);
        msg!("Min bid: {} lamports", auction.min_bid);
        msg!("Ends at: {}", auction.end_time);

        Ok(())
    }

    pub fn place_bid(
        ctx: Context<PlaceBid>,
        encrypted_bid: Vec<u8>,
        deposit: u64,
    ) -> Result<()> {
        let auction = &mut ctx.accounts.auction;
        let bid     = &mut ctx.accounts.bid;
        let clock   = Clock::get()?;

        require!(auction.is_active, AuctionError::AuctionNotActive);
        require!(
            clock.unix_timestamp < auction.end_time,
            AuctionError::AuctionEnded
        );
        require!(deposit >= auction.min_bid, AuctionError::DepositTooLow);
        require!(encrypted_bid.len() > 0, AuctionError::EmptyBid);

        let transfer_ix = anchor_lang::solana_program::system_instruction::transfer(
            &ctx.accounts.bidder.key(),
            &ctx.accounts.escrow.key(),
            deposit,
        );
        anchor_lang::solana_program::program::invoke(
            &transfer_ix,
            &[
                ctx.accounts.bidder.to_account_info(),
                ctx.accounts.escrow.to_account_info(),
                ctx.accounts.system_program.to_account_info(),
            ],
        )?;

        bid.bidder        = ctx.accounts.bidder.key();
        bid.auction       = auction.key();
        bid.encrypted_bid = encrypted_bid;
        bid.deposit       = deposit;
        bid.is_refunded   = false;
        bid.created_at    = clock.unix_timestamp;
        bid.bump          = ctx.bumps.bid;

        auction.bid_count += 1;

        msg!("Bid placed on auction: {}", auction.property_id);
        msg!("Bidder: {}", bid.bidder);
        msg!("Deposit locked: {} lamports", deposit);

        Ok(())
    }

    pub fn close_auction(
        ctx: Context<CloseAuction>,
        winner: Pubkey,
        winning_bid: u64,
    ) -> Result<()> {
        let auction = &mut ctx.accounts.auction;
        let clock   = Clock::get()?;

        require!(auction.is_active, AuctionError::AuctionNotActive);
        require!(
            clock.unix_timestamp >= auction.end_time,
            AuctionError::AuctionNotEnded
        );
        require!(
            winning_bid >= auction.min_bid,
            AuctionError::BidBelowMinimum
        );

        auction.winner      = winner;
        auction.winning_bid = winning_bid;
        auction.is_active   = false;

        msg!("Auction closed for: {}", auction.property_id);
        msg!("Winner: {}", auction.winner);
        msg!("Winning bid: {} lamports", auction.winning_bid);

        Ok(())
    }

    pub fn claim_refund(ctx: Context<ClaimRefund>) -> Result<()> {
        let auction = &ctx.accounts.auction;
        let bid     = &mut ctx.accounts.bid;

        require!(!auction.is_active, AuctionError::AuctionStillActive);
        require!(
            bid.bidder != auction.winner,
            AuctionError::WinnerCannotRefund
        );
        require!(!bid.is_refunded, AuctionError::AlreadyRefunded);

        let refund_amount = bid.deposit;
        **ctx.accounts.escrow
            .to_account_info()
            .try_borrow_mut_lamports()? -= refund_amount;
        **ctx.accounts.bidder
            .to_account_info()
            .try_borrow_mut_lamports()? += refund_amount;

        bid.is_refunded = true;

        msg!("Refund of {} lamports sent to {}",
            refund_amount,
            bid.bidder
        );

        Ok(())
    }
}

#[derive(Accounts)]
#[instruction(property_id: String)]
pub struct CreateAuction<'info> {
    #[account(
        init,
        payer = seller,
        space = AuctionAccount::LEN,
        seeds = [b"auction", seller.key().as_ref(), property_id.as_bytes()],
        bump
    )]
    pub auction: Account<'info, AuctionAccount>,

    #[account(mut)]
    pub seller: Signer<'info>,

    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct PlaceBid<'info> {
    #[account(
        mut,
        seeds = [b"auction", auction.seller.as_ref(),
                 auction.property_id.as_bytes()],
        bump = auction.bump
    )]
    pub auction: Account<'info, AuctionAccount>,

    #[account(
        init,
        payer = bidder,
        space = BidAccount::LEN,
        seeds = [b"bid", auction.key().as_ref(), bidder.key().as_ref()],
        bump
    )]
    pub bid: Account<'info, BidAccount>,

    #[account(mut)]
    pub bidder: Signer<'info>,

    /// CHECK: escrow account to hold deposits
    #[account(
        mut,
        seeds = [b"escrow", auction.key().as_ref()],
        bump
    )]
    pub escrow: UncheckedAccount<'info>,

    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct CloseAuction<'info> {
    #[account(
        mut,
        seeds = [b"auction", seller.key().as_ref(),
                 auction.property_id.as_bytes()],
        bump = auction.bump,
        has_one = seller
    )]
    pub auction: Account<'info, AuctionAccount>,

    #[account(mut)]
    pub seller: Signer<'info>,
}

#[derive(Accounts)]
pub struct ClaimRefund<'info> {
    #[account(
        seeds = [b"auction", auction.seller.as_ref(),
                 auction.property_id.as_bytes()],
        bump = auction.bump
    )]
    pub auction: Account<'info, AuctionAccount>,

    #[account(
        mut,
        seeds = [b"bid", auction.key().as_ref(),
                 bidder.key().as_ref()],
        bump = bid.bump,
        has_one = bidder
    )]
    pub bid: Account<'info, BidAccount>,

    #[account(mut)]
    pub bidder: Signer<'info>,

    /// CHECK: escrow that holds the deposits
    #[account(
        mut,
        seeds = [b"escrow", auction.key().as_ref()],
        bump
    )]
    pub escrow: UncheckedAccount<'info>,
}

#[account]
pub struct AuctionAccount {
    pub seller:      Pubkey,
    pub property_id: String,
    pub description: String,
    pub min_bid:     u64,
    pub start_time:  i64,
    pub end_time:    i64,
    pub is_active:   bool,
    pub winner:      Pubkey,
    pub winning_bid: u64,
    pub bid_count:   u32,
    pub bump:        u8,
}

impl AuctionAccount {
    pub const LEN: usize = 8
        + 32
        + (4 + 64)
        + (4 + 200)
        + 8
        + 8
        + 8
        + 1
        + 32
        + 8
        + 4
        + 1;
}

#[account]
pub struct BidAccount {
    pub bidder:        Pubkey,
    pub auction:       Pubkey,
    pub encrypted_bid: Vec<u8>,
    pub deposit:       u64,
    pub is_refunded:   bool,
    pub created_at:    i64,
    pub bump:          u8,
}

impl BidAccount {
    pub const LEN: usize = 8
        + 32
        + 32
        + (4 + 256)
        + 8
        + 1
        + 8
        + 1;
}

#[error_code]
pub enum AuctionError {
    #[msg("Minimum bid must be greater than zero")]
    InvalidMinBid,
    #[msg("Duration must be greater than zero")]
    InvalidDuration,
    #[msg("Property ID too long (max 64 characters)")]
    PropertyIdTooLong,
    #[msg("Description too long (max 200 characters)")]
    DescriptionTooLong,
    #[msg("Auction is not active")]
    AuctionNotActive,
    #[msg("Auction has already ended")]
    AuctionEnded,
    #[msg("Deposit is below minimum bid")]
    DepositTooLow,
    #[msg("Encrypted bid cannot be empty")]
    EmptyBid,
    #[msg("Auction has not ended yet")]
    AuctionNotEnded,
    #[msg("Bid is below the minimum required")]
    BidBelowMinimum,
    #[msg("Auction is still active")]
    AuctionStillActive,
    #[msg("Winner cannot claim a refund")]
    WinnerCannotRefund,
    #[msg("Refund already claimed")]
    AlreadyRefunded,
}

//